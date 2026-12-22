//! Additional passes for stable Rust. The original erase/check modes are independent.
use super::{Kind, Token, annotations, erase, group_end, lex};
use std::fs;
use std::io::Write;

use super::{profile::Profile, rules};

pub(super) fn run(args: &[String], verify: bool) -> Result<(), String> {
    let mut paths = Vec::new();
    let (mut file, mut module, mut relax) = (None, None, false);
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--" => {
                paths.extend(args);
                break;
            }
            "--config" if file.is_none() => {
                file = Some(args.next().ok_or("missing --config value")?)
            }
            "--module" if module.is_none() => {
                module = Some(args.next().ok_or("missing --module value")?)
            }
            "--relax-inlining" if !relax => relax = true,
            s if s.starts_with('-') => return Err(format!("unknown or repeated option {s}")),
            _ => paths.push(arg),
        }
    }
    let [input, output] = paths[..] else {
        return Err(super::HELP.to_string());
    };
    let profile = Profile::load(file)?;
    if relax && profile.optimization.relax_inline_always.is_empty() {
        return Err("--relax-inlining requires configured macro targets".into());
    }
    let source = fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
    let mut rust = translate_with(&source, &profile).map_err(|e| format!("{input}: {e}"))?;
    if relax {
        for target in profile.macro_targets(input, module) {
            rust = rules::relax_inlining(&rust, target, &profile.optimization.methods)
                .map_err(|e| format!("{input}: {e}"))?;
        }
    }
    if verify {
        let actual = fs::read_to_string(output).map_err(|e| format!("{output}: {e}"))?;
        if actual != rust {
            return Err(format!("{output}: differs from fresh translation"));
        }
    } else {
        fs::File::create_new(output)
            .and_then(|mut f| f.write_all(rust.as_bytes()))
            .map_err(|e| format!("{output}: {e}"))?;
    }
    Ok(())
}

pub(super) fn starts(t: &[Token], pat: &[&str]) -> bool {
    t.len() >= pat.len() && t.iter().zip(pat).all(|(tok, name)| tok.text == *name)
}

// Select only the explicit reference implementation supplied after each asm variant.
// Unknown declarations must fail rather than accepting an empty implementation.
fn lower_declarations(source: &str) -> Result<String, String> {
    let tokens = lex(source)?;
    let mut edits = Vec::new();
    let mut i = 0;
    // Rattle names loops for proof goals. Keep names used for control flow.
    let referenced: std::collections::HashSet<&str> = tokens
        .windows(3)
        .filter(|w| matches!(w[0].text.as_str(), "continue" | "break") && w[1].text == "'")
        .map(|w| w[2].text.as_str())
        .collect();
    let mut asm = false;
    while i < tokens.len() {
        let t = &tokens[i..];
        let n = if starts(t, &["asm", "fn"]) {
            if asm {
                return Err("nested asm declaration".into());
            }
            asm = true;
            1
        } else if asm
            && starts(t, &["for"])
            && t.get(1)
                .is_some_and(|v| v.kind == Kind::Literal && v.text.starts_with('"'))
            && starts(&t[2..], &["{"])
        {
            let end = group_end(t, 2)?;
            if !starts(&t[end..], &["{"]) {
                return Err("asm fn lacks a portable body".into());
            }
            asm = false;
            end
        } else if t.len() >= 4
            && t[0].text == "'"
            && t[1].kind == Kind::Ident
            && t[2].text == ":"
            && matches!(t[3].text.as_str(), "while" | "loop" | "for")
            && !referenced.contains(t[1].text.as_str())
        {
            3
        } else if starts(t, &["always", "io", "{"]) {
            group_end(t, 2)?
        } else if t.len() >= 4
            && starts(t, &["<", "level"])
            && t[2].kind == Kind::Ident
            && t[3].text == ">"
        {
            4
        } else if t.len() >= 4
            && starts(t, &[",", "level"])
            && t[2].kind == Kind::Ident
            && t[3].text == ">"
        {
            3
        } else if t.len() >= 8
            && starts(t, &["where"])
            && t[1].kind == Kind::Ident
            && starts(&t[2..], &[">", "="])
            && t[4].kind == Kind::Literal
            && starts(&t[5..], &[",", "logic"])
            && t[7].text == t[1].text
        {
            8
        } else {
            i += 1;
            continue;
        };
        edits.push((i, i + n));
        i += n;
    }
    if asm {
        return Err("asm fn lacks a target and a portable body".into());
    }
    Ok(erase(source, &tokens, &edits))
}

// Rattle core/num/elementary/narrow uses the f64 result rounded to f32.
// Limit this rule to direct calls on the single argument of a unary f32 function.
fn widen_elementary(source: &str, names: &[String]) -> Result<String, String> {
    if names.is_empty() {
        return Ok(source.to_owned());
    }
    let tokens = lex(source)?;
    let mut out = String::new();
    let mut pos = 0;
    for (start, head) in tokens.windows(11).enumerate() {
        if head[0].text != "fn"
            || head[2].text != "("
            || head[3].kind != Kind::Ident
            || !starts(&head[4..], &[":", "f32", ")", "-", ">", "f32", "{"])
        {
            continue;
        }
        let arg = &head[3].text;
        let end = group_end(&tokens, start + 10)?;
        let body = &tokens[start + 11..end - 1];
        if body.iter().any(|v| v.text == "{" || v.text == "|")
            || body
                .windows(2)
                .any(|w| w[0].text == "let" && w[1].text == *arg)
        {
            continue;
        }
        for (i, call) in body.windows(5).enumerate() {
            if call[0].text != *arg
                || call[1].text != "."
                || !names.contains(&call[2].text)
                || !starts(&call[3..], &["(", ")"])
                || (i > 0 && (body[i - 1].text == "." || body[i - 1].text == ":"))
            {
                continue;
            }
            out.push_str(&source[pos..call[0].start]);
            let needs_group = body
                .get(i + 5)
                .is_some_and(|tok| matches!(tok.text.as_str(), "." | "<" | ">"));
            if needs_group {
                out.push('(');
            }
            out.push_str(&format!("f64::from({arg}).{}() as f32", call[2].text));
            if needs_group {
                out.push(')');
            }
            pos = call[4].end;
        }
    }
    out.push_str(&source[pos..]);
    Ok(out)
}

#[cfg(test)]
fn translate(source: &str) -> Result<String, String> {
    translate_with(source, &Profile::parse("")?)
}

pub(super) fn translate_with(source: &str, profile: &Profile) -> Result<String, String> {
    let tokens = lex(source)?;
    let clean = erase(source, &tokens, &annotations(&tokens)?);
    let plain = widen_elementary(&lower_declarations(&clean)?, &profile.widen_f32)?;
    let tokens = lex(&plain)?;
    let replacement = profile.replacements(&tokens);
    let mut out = String::new();
    let (mut pos, mut i, mut depth) = (0, 0, 0usize);
    let mut main = false;
    while i < tokens.len() {
        let t = &tokens[i..];
        let (n, text) = if depth == 0 && starts(t, &["fn", "main", "(", ")", "-", ">", "u8"]) {
            main = true;
            (2, "fn rt2rs_entry")
        } else {
            replacement(t).unwrap_or((1, ""))
        };
        for token in &t[..n] {
            match token.text.as_str() {
                "{" => depth += 1,
                "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if text.is_empty() {
            i += 1;
            continue;
        }
        out.push_str(&plain[pos..t[0].start]);
        out.push_str(text);
        pos = t[n - 1].end;
        i += n;
    }
    out.push_str(&plain[pos..]);
    let mut out = rules::apply(&out, profile)?;
    if main {
        out.push_str("\nfn main() -> std::process::ExitCode { std::process::ExitCode::from(rt2rs_entry()) }\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_flow_survives_proof_labels() {
        let out = translate("'go: loop { 'proof: while a { break 'go; } }").unwrap();
        assert!(out.contains("'go: loop"));
        assert!(out.contains("break 'go;"));
        assert!(!out.contains("'proof"));
    }

    #[test]
    fn raw_literal_remains_opaque() {
        let input = r###"let s = r##"x" requires { false } std::thread"##;"###;
        assert_eq!(translate(input).unwrap(), input);
        assert!(translate("prove!").is_err());
    }

    #[test]
    fn widen_scalar_calls_only() {
        let cfg = Profile::parse(r#"widen_f32=["exp"]"#).unwrap();
        let out = translate_with(
            "fn lift(v:f32)->f32{v.exp()} fn leave(v:f64)->f64{v.exp()}",
            &cfg,
        )
        .unwrap();
        assert!(out.contains("f64::from(v).exp() as f32"));
        assert!(out.contains("->f64{v.exp()}"));
    }
    #[test]
    fn keeps_values_and_literals() {
        let src = r#"fn main<level l>() -> u8 where l >= 1, logic l
        always io { x { y } } ensures io { ok }
        { let s = "always io {} std::thread"; 7 }"#;
        let s = translate(src).unwrap();
        assert!(s.contains(r#""always io {} std::thread"; 7"#));
        assert!(s.contains("ExitCode::from(rt2rs_entry())"));
        assert!(!s.contains("level l"));
    }
    #[test]
    fn uses_asm_fallback_only() {
        let s = translate("pub asm fn x() -> u8 for \"v3\" { body } { 4 }").unwrap();
        assert_eq!(
            s.split_whitespace().collect::<Vec<_>>().join(" "),
            "pub fn x() -> u8 { 4 }"
        );
        assert!(translate("asm fn x() for \"v3\" { body };").is_err());
    }
    #[test]
    fn keeps_lifetime_and_regular_bounds() {
        let s = translate(
            "impl<'a, level l> X<'a> where l >= 2, logic l { fn f<T>() where T: Copy {} }",
        )
        .unwrap();
        assert!(s.contains("impl<'a> X<'a>"));
        assert!(s.contains("where T: Copy"));
    }
}
