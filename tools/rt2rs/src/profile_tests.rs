use super::{portable::translate_with, profile::Profile, rules};

fn convert(src: &str, config: &str) -> String {
    translate_with(src, &Profile::parse(config).unwrap()).unwrap()
}

#[test]
fn patterns_are_token_based_and_prefer_longest_match() {
    let profile = r#"
        [imports]
        "std::io" = "host::io"
        "std::io::File" = "host::Handle"
        [rewrites]
        "job.take()" = "job.take().unwrap()"
    "#;
    let input = r#"// std::io::File
"job.take()"; std :: io :: File; std::io; job . take (); job.taken();"#;
    assert_eq!(
        convert(input, profile),
        r#"// std::io::File
"job.take()"; host::Handle; host::io; job.take().unwrap(); job.taken();"#
    );
}

#[test]
fn condition_and_extension_imports_are_per_file() {
    let profile = r#"
        [imports]
        "device::open" = { path = "driver::open", when = ".listen" }
        [extensions]
        listen = "driver::Read"
        receive = "driver::Read"
    "#;
    let input = r#"device::open(); ".listen";"#;
    assert_eq!(convert(input, profile), input);
    let out = convert("device::open().listen().receive();", profile);
    assert_eq!(
        out,
        "driver::open().listen().receive();\nuse driver::Read as _;\n"
    );
    assert_eq!(convert(input, ""), input);
}

#[test]
fn derives_keep_other_items_in_order() {
    let profile = "[derives]\nWire = 'crate::wire::encode'";
    for list in [
        "Wire, Clone, Copy",
        "Clone, Wire, Copy",
        "Clone, Copy, Wire",
    ] {
        let out = convert(&format!("#[derive({list})] pub struct A;"), profile);
        assert_eq!(
            out,
            "#[derive(Clone, Copy)] pub struct A;\ncrate::wire::encode! {\npub struct A;\n}\n"
        );
    }
    let input = "#[derive(Wire)] enum Item { A, B }";
    assert_eq!(convert(input, ""), input);
    let out = convert(input, profile);
    assert!(!out.contains("#[derive"));
    assert_eq!(out.matches("enum Item { A, B }").count(), 2);
    assert_eq!(convert("derive()(value)", profile), "derive()(value)");
}

#[test]
fn contracts_leave_real_drop_implementations_and_bindings_intact() {
    let out = convert(
        "impl Drop for A { fn drop(&mut self) total_if { true }; }
         impl Drop for B { fn drop(&mut self) { release(); } }
         fn f(total_if: bool) { g(total_if); }",
        "",
    );
    assert!(!out.contains("for A"));
    assert!(out.contains("impl Drop for B { fn drop(&mut self) { release(); } }"));
    assert!(out.contains("fn f(total_if: bool) { g(total_if); }"));
    for word in super::CLAUSES {
        let binding = format!("fn f({word}: bool) {{ g({word}); }}");
        assert_eq!(convert(&binding, ""), binding);
        assert!(translate_with(&format!("fn f() {word};"), &Profile::default()).is_err());
    }
}

#[test]
fn structural_rules_respect_context() {
    let cfg = r#"
        strip_attributes = ["memo"]
        [traits]
        Encoder = "Sized + Send"
        [bounds]
        Witness = "host::Marker"
        [methods]
        old = "new"
        [levels]
        variables = ["u"]
        single = ["Sink"]
        leading = ["List"]
    "#;
    let out = convert(
        "#[memo(id)] trait Encoder { fn f<level u, T: Witness>(x: List<u, T>) -> Sink<u>; }
         x.old(); x.old; path::Witness; Vec<0>;",
        cfg,
    );
    assert!(out.contains("trait Encoder: Sized + Send"));
    assert!(!out.contains("memo"));
    assert!(out.contains("T: host::Marker>(x: List< T>) -> Sink;"));
    assert!(out.contains("x.new(); x.old; path::Witness; Vec<0>;"));
}

#[test]
fn extern_blocks_need_an_explicit_provider() {
    let src = r#"#[rust_path = "port"]
unsafe extern "Rust" {
    pub type Handle;
    #[rust_name = "Handle::read"]
    pub safe fn fetch(h: &Handle, n: usize) -> u8;
}
unsafe impl Drop for Handle { fn drop(&mut self); }"#;
    assert!(translate_with(src, &Profile::default()).is_err());
    let cfg = "[extern]\nport = 'driver::native'";
    assert_eq!(
        convert(src, cfg),
        "pub use driver::native::Handle;\npub fn fetch(h: &Handle, n: usize) -> u8 { driver::native::Handle::read(h,n) }\n"
    );
    for invalid in ["pub safe fn", "pub type Item", "pub safe fn f("] {
        let text = format!("#[rust_path = \"port\"] unsafe extern \"Rust\" {{ {invalid} }}");
        assert!(translate_with(&text, &Profile::parse(cfg).unwrap()).is_err());
    }
}

#[test]
fn relaxation_is_limited_to_the_selected_module_macro_and_methods() {
    let p = Profile::parse(
        r#"
        [optimization]
        relax_inline_always = ["io::wire::emit"]
        methods = ["encode"]
    "#,
    )
    .unwrap();
    let path = "/tree/io/src/wire.rt";
    assert_eq!(p.macro_targets(path, None).collect::<Vec<_>>(), ["emit"]);
    assert_eq!(p.macro_targets(path, Some("io::other")).count(), 0);
    assert_eq!(p.macro_targets("alt.rt", Some("io::wire")).count(), 1);
    let src = "macro_rules! emit { () => {
        #[inline(always)] fn encode() {}
        #[inline(always)] fn decode() {}
    } }
    #[inline(always)] fn encode() {}";
    let out = rules::relax_inlining(src, "emit", &p.optimization.methods).unwrap();
    assert_eq!(out, src.replacen("#[inline(always)]", "#[inline]", 1));
    assert!(rules::relax_inlining(src, "other", &[]).is_err());
    assert!(rules::relax_inlining(src, "emit", &["other".into()]).is_err());
}

#[test]
fn malformed_profiles_are_errors() {
    for cfg in [
        "[method]\na='b'",
        "[imports]\na='read()'",
        "[imports]\na={path='b', when=''}",
        "[rewrites]\n'// empty'='new'",
        "[rewrites]\n'old()'='other'\n'old ()'='new'",
        "[optimization]\nrelax_inline_always=['unqualified']",
    ] {
        assert!(Profile::parse(cfg).is_err(), "{cfg}");
    }
}
