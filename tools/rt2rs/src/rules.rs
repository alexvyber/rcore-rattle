//! Structural rewrites that require matching a declaration or its context.
use super::{Token, group_end, lex, portable::starts, profile::Profile};

pub fn relax_inlining(src: &str, name: &str, methods: &[String]) -> Result<String, String> {
    let tokens = lex(src)?;
    let start = tokens
        .windows(4)
        .position(|w| starts(w, &["macro_rules", "!", name, "{"]))
        .ok_or_else(|| format!("missing macro {name}"))?;
    let end = group_end(&tokens, start + 3)?;
    let mut hints = Vec::new();
    for w in tokens[start..end].windows(9) {
        if starts(w, &["#", "[", "inline", "(", "always", ")", "]", "fn"])
            && (methods.is_empty() || methods.contains(&w[8].text))
        {
            hints.push((w[3].start..w[5].end, &w[8].text));
        }
    }
    if hints.is_empty()
        || methods
            .iter()
            .any(|m| !hints.iter().any(|(_, item)| *item == m))
    {
        return Err(format!("missing forced inlining hint in {name}"));
    }
    let mut out = src.to_owned();
    for (range, _) in hints.into_iter().rev() {
        out.replace_range(range, "");
    }
    Ok(out)
}

// Keep native derives in place. Pass the declaration to the configured
// declarative macros, in order, without consuming the declaration itself.
fn expand_derives(
    src: &str,
    t: &[Token],
    p: &Profile,
    extra: &mut String,
) -> Result<Option<(usize, String)>, String> {
    let end = group_end(t, 1)?;
    if end < 6 || !starts(&t[end - 2..], &[")", "]"]) {
        return Err("invalid derive list".into());
    }
    let mut keep = Vec::new();
    let mut calls = Vec::new();
    for item in t[4..end - 2]
        .split(|x| x.text == ",")
        .filter(|item| !item.is_empty())
    {
        if item.len() == 1
            && let Some(target) = p.derives.get(&item[0].text)
        {
            calls.push(target);
        } else {
            keep.push(&src[item[0].start..item.last().unwrap().end]);
        }
    }
    if calls.is_empty() {
        return Ok(None);
    }
    let open = end
        + t[end..]
            .iter()
            .position(|x| matches!(x.text.as_str(), "{" | ";"))
            .ok_or("missing derive item")?;
    let close = if t[open].text == "{" {
        group_end(t, open)?
    } else {
        open + 1
    };
    let decl = &src[t[end].start..t[close - 1].end];
    for target in calls {
        extra.push_str(&format!("\n{target}! {{\n{decl}\n}}\n"));
    }
    Ok(Some((
        end,
        if keep.is_empty() {
            String::new()
        } else {
            format!("#[derive({})]", keep.join(", "))
        },
    )))
}

pub fn apply(plain: &str, p: &Profile) -> Result<String, String> {
    let toks = lex(plain)?;
    if starts(&toks, &["#", "[", "rust_path", "="]) {
        let name = toks
            .get(4)
            .ok_or("missing external path")?
            .text
            .trim_matches('"');
        let target = p
            .bindings
            .get(name)
            .ok_or_else(|| format!("no [extern] mapping for {name:?}"))?;
        return facade(plain, &toks, target);
    }
    let mut i = 0;
    let mut pos = 0;
    let mut out = String::new();
    let mut extra = String::new();
    let levels = &p.levels;
    while i < toks.len() {
        let t = &toks[i..];
        let at = |n: usize| t.get(n).map_or("", |x| x.text.as_str());
        let prev = if i > 0 { toks[i - 1].text.as_str() } else { "" };
        let variable = |s: &str| levels.variables.iter().any(|v| v == s);
        let (n, change) = if starts(t, &["trait"])
            && at(2) == "{"
            && let Some(bounds) = p.traits.get(at(1))
        {
            (2, format!("trait {}: {bounds}", at(1)))
        } else if prev == "."
            && at(1) == "("
            && let Some(value) = p.methods.get(at(0))
        {
            (1, value.clone())
        } else if starts(t, &["#", "["]) && p.strip_attributes.iter().any(|x| x == at(2)) {
            (group_end(t, 1)?, String::new())
        } else if starts(t, &["#", "[", "derive", "("])
            && let Some(change) = expand_derives(plain, t, p, &mut extra)?
        {
            change
        } else if starts(t, &["derive", "(", ")", "("])
            && starts(&t[group_end(t, 3)?..], &["=", ">"])
        {
            (3, String::new())
        } else if at(0) == "impl" && declaration_only(t)? {
            (
                group_end(t, t.iter().position(|v| v.text == "{").unwrap())?,
                String::new(),
            )
        } else if at(0) == "level" && variable(at(1)) && matches!(prev, "<" | ",") && at(2) == "," {
            (3, String::new())
        } else if at(0) == "logic" && variable(at(1)) && at(2) == "{" {
            (2, String::new())
        } else if at(0) == "<"
            && (variable(at(1)) || at(1) == "0")
            && at(2) == ">"
            && levels.single.iter().any(|x| x == prev)
        {
            (3, String::new())
        } else if variable(at(0))
            && prev == "<"
            && at(1) == ","
            && i >= 2
            && levels.leading.contains(&toks[i - 2].text)
        {
            (2, String::new())
        } else if (prev == "+" || (prev == ":" && (i < 2 || toks[i - 2].text != ":")))
            && let Some(target) = p.bounds.get(at(0))
        {
            (1, target.clone())
        } else {
            i += 1;
            continue;
        };
        out.push_str(&plain[pos..t[0].start]);
        out.push_str(&change);
        pos = t[n - 1].end;
        i += n;
    }
    out.push_str(&plain[pos..]);
    out.push_str(&extra);
    let mut imported = std::collections::BTreeSet::new();
    for (name, target) in &p.extensions {
        if toks.iter().any(|t| t.text == *name) && imported.insert(target) {
            out.push_str(&format!("\nuse {target} as _;\n"));
        }
    }
    // Attributes on erased proof members can leave a trailing doc comment.
    // Alter comments only in the gaps between tokens.
    let mut bytes = out.into_bytes();
    let text = std::str::from_utf8(&bytes).unwrap();
    let mut prev = 0;
    let end = text.len();
    for (start, finish, closing) in lex(text)?
        .into_iter()
        .map(|t| (t.start, t.end, t.text == "}"))
        .chain([(end, end, true)])
    {
        if closing {
            for i in prev..start.saturating_sub(2) {
                if &bytes[i..i + 3] == b"///" {
                    bytes[i + 2] = b' ';
                }
            }
        }
        prev = finish;
    }
    Ok(String::from_utf8(bytes).unwrap())
}

// A prototype of drop supplies a contract on compiler-generated field
// destruction. Rust generates that glue without an explicit impl.
fn declaration_only(t: &[Token]) -> Result<bool, String> {
    let Some(open) = t.iter().position(|x| matches!(x.text.as_str(), "{" | ";")) else {
        return Ok(false);
    };
    if t[open].text != "{" || !t[..open].iter().any(|x| x.text == "Drop") {
        return Ok(false);
    }
    let end = group_end(t, open)?;
    if !starts(&t[open + 1..], &["fn", "drop", "("]) {
        return Ok(false);
    }
    let after = group_end(t, open + 3)?;
    Ok(after + 2 == end && t[after].text == ";")
}

// Delegate imported functions and ownership of opaque types to a Rust crate.
fn facade(src: &str, t: &[Token], target_crate: &str) -> Result<String, String> {
    let open = group_end(t, 1)?;
    if !starts(&t[open..], &["unsafe", "extern", "\"Rust\"", "{"]) {
        return Err("expected Rust imports".into());
    }
    let end = group_end(t, open + 3)? - 1;
    let mut i = open + 4;
    let mut out = String::new();
    while i < end {
        if starts(&t[i..], &["pub", "type"]) {
            out.push_str(&format!("pub use {target_crate}::{};\n", t[i + 2].text));
            i += 1 + t[i..end]
                .iter()
                .position(|x| x.text == ";")
                .ok_or("unterminated extern type")?;
            continue;
        }
        let mut target = None;
        if starts(&t[i..], &["#", "[", "rust_name", "="]) {
            target = Some(t[i + 4].text.trim_matches('"'));
            i = group_end(t, i + 1)?;
        }
        if !starts(&t[i..], &["pub", "safe", "fn"]) {
            return Err(format!("unsupported Rust import at {}", t[i].start));
        }
        let name = &t.get(i + 3).ok_or("missing extern fn name")?.text;
        if t.get(i + 4).is_none_or(|tok| tok.text != "(") {
            return Err(format!("missing arguments for {name}"));
        }
        let close = group_end(&t[..end], i + 4)?;
        let semi = close
            + t[close..end]
                .iter()
                .position(|x| x.text == ";")
                .ok_or("missing semicolon")?;
        let args = t[i + 5..close - 1]
            .split(|x| x.text == ",")
            .filter(|a| !a.is_empty())
            .map(|a| a[0].text.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let signature = &src[t[i + 2].start..t[semi - 1].end];
        let dest = target.unwrap_or(name);
        out.push_str(&format!(
            "pub {signature} {{ {target_crate}::{dest}({args}) }}\n"
        ));
        i = semi + 1;
    }
    i = end + 1;
    while i < t.len() {
        if !starts(&t[i..], &["unsafe", "impl", "Drop", "for"]) || !declaration_only(&t[i + 1..])? {
            return Err("unexpected item after Rust imports".into());
        }
        i = group_end(t, i + 5)?;
    }
    Ok(out)
}
