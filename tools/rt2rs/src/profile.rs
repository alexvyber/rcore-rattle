//! Declarative, token-based translation rules. Files never execute config code.
use super::{Token, lex};
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

type Map = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Import {
    Path(String),
    Conditional { path: String, when: String },
}

struct Rule {
    pattern: Vec<String>,
    replacement: String,
    when: Option<Vec<String>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    imports: BTreeMap<String, Import>,
    rewrites: Map,
    pub methods: Map,
    pub extensions: Map,
    pub derives: Map,
    pub traits: Map,
    pub bounds: Map,
    #[serde(rename = "extern")]
    pub bindings: Map,
    pub strip_attributes: Vec<String>,
    pub widen_f32: Vec<String>,
    pub levels: Levels,
    pub optimization: Optimization,
    // Interpreted only by the workspace generator.
    #[serde(rename = "workspace")]
    _workspace: Option<serde::de::IgnoredAny>,
    #[serde(skip)]
    rules: Vec<Rule>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Levels {
    pub variables: Vec<String>,
    pub single: Vec<String>,
    pub leading: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Optimization {
    pub relax_inline_always: Vec<String>,
    pub methods: Vec<String>,
}

fn ident(s: &str) -> bool {
    s.starts_with(super::is_ident_start) && s.chars().all(super::is_ident_char)
}

fn path(s: &str) -> bool {
    s.strip_prefix("::").unwrap_or(s).split("::").all(ident)
}

fn pattern(s: &str) -> Result<Vec<String>, String> {
    let tokens = lex(s)?;
    if tokens.is_empty() {
        return Err(format!("empty token pattern {s:?}"));
    }
    Ok(tokens.into_iter().map(|t| t.text).collect())
}

fn matches(tokens: &[Token], keys: &[String]) -> bool {
    tokens.len() >= keys.len() && tokens.iter().zip(keys).all(|(t, k)| t.text == *k)
}

impl Profile {
    pub fn load(file: Option<&str>) -> Result<Self, String> {
        match file {
            None => Self::parse(""),
            Some(f) => {
                let text = fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?;
                Self::parse(&text).map_err(|e| format!("{f}: {e}"))
            }
        }
    }

    pub fn parse(src: &str) -> Result<Self, String> {
        let mut p: Self = toml::from_str(src).map_err(|e| e.to_string())?;
        let mut defaults: Self =
            toml::from_str(include_str!("imports.toml")).map_err(|e| e.to_string())?;
        defaults.imports.append(&mut p.imports);
        defaults.extensions.append(&mut p.extensions);
        p.extensions = defaults.extensions;
        for (from, import) in defaults.imports {
            let (to, when) = match import {
                Import::Path(to) => (to, None),
                Import::Conditional { path, when } => (path, Some(pattern(&when)?)),
            };
            if !path(&from) || !path(&to) {
                return Err(format!("invalid import mapping {from:?} -> {to:?}"));
            }
            p.rules.push(Rule {
                pattern: pattern(&from)?,
                replacement: to,
                when,
            });
        }
        for (k, v) in p
            .derives
            .iter()
            .chain(&p.bounds)
            .chain(&p.extensions)
            .chain(&p.bindings)
        {
            if !ident(k) || !path(v) {
                return Err(format!("invalid name or path {k:?} -> {v:?}"));
            }
        }
        for (k, v) in &p.traits {
            if !ident(k) || !v.split('+').all(|bound| path(bound.trim())) {
                return Err(format!("invalid trait or bounds for {k:?}"));
            }
        }
        for (k, v) in &p.methods {
            if !ident(k) || !ident(v) {
                return Err(format!("invalid method mapping {k:?} -> {v:?}"));
            }
        }
        for name in p
            .strip_attributes
            .iter()
            .chain(&p.widen_f32)
            .chain(&p.levels.variables)
            .chain(&p.levels.single)
            .chain(&p.levels.leading)
            .chain(&p.optimization.methods)
        {
            if !ident(name) {
                return Err(format!("invalid identifier {name:?}"));
            }
        }
        for target in &p.optimization.relax_inline_always {
            if !path(target) || !target.contains("::") {
                return Err(format!("expected a qualified macro name, got {target:?}"));
            }
        }
        for (from, to) in std::mem::take(&mut p.rewrites) {
            let keys = pattern(&from)?;
            if lex(&to)?.is_empty() {
                return Err(format!("empty rewrite in {from:?} -> {to:?}"));
            }
            if p.rules.iter().any(|r| keys == r.pattern) {
                return Err(format!("duplicate token rule {from:?}"));
            }
            p.rules.push(Rule {
                pattern: keys,
                replacement: to,
                when: None,
            });
        }
        p.rules.sort_by_key(|r| std::cmp::Reverse(r.pattern.len()));
        Ok(p)
    }

    pub fn replacements<'a>(
        &'a self,
        tokens: &[Token],
    ) -> impl Fn(&[Token]) -> Option<(usize, &'a str)> {
        let active = self
            .rules
            .iter()
            .filter(|r| {
                r.when
                    .as_ref()
                    .is_none_or(|keys| tokens.windows(keys.len()).any(|t| matches(t, keys)))
            })
            .collect::<Vec<_>>();
        move |t| {
            active
                .iter()
                .find(|r| matches(t, &r.pattern))
                .map(|r| (r.pattern.len(), r.replacement.as_str()))
        }
    }

    // Module names normally come from the workspace. Also support direct
    // calls with conventional <crate>/src/<module>.rt source paths.
    pub fn macro_targets<'a>(
        &'a self,
        input: &str,
        module: Option<&str>,
    ) -> impl Iterator<Item = &'a str> {
        let components = Path::new(input).with_extension("");
        let inferred = components
            .iter()
            .filter_map(|s| s.to_str())
            .filter(|s| *s != "src")
            .collect::<Vec<_>>()
            .join("::");
        self.optimization
            .relax_inline_always
            .iter()
            .filter_map(move |target| {
                let (prefix, name) = target.rsplit_once("::")?;
                let applies = module.map_or_else(
                    || inferred == prefix || inferred.ends_with(&format!("::{prefix}")),
                    |m| m == prefix,
                );
                applies.then_some(name)
            })
    }
}
