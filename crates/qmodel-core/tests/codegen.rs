use qmodel_core::check;
use qmodel_core::codegen::{generate_files, Language};

fn package_model(path: &str, codegen: &str, uint_type: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="{codegen}">
<package name="Shared">
    <attribute name="count" type="{uint_type}" visibility="public">
        <code><![CDATA[42]]></code>
    </attribute>
    <operation name="inc" type="{uint_type}" visibility="public">
        <param name="v" type="{uint_type}"/>
        <code><![CDATA[return v + 1;]]></code>
    </operation>
    <package name="Inner">
        <attribute name="flag" type="bool" visibility="private">
            <code><![CDATA[true]]></code>
        </attribute>
    </package>
</package>
<file path="{path}">
    <text><![CDATA[$declare${{Shared::count}}
$declare${{Shared::inc}}
$declare${{Shared::Inner::flag}}
$define${{Shared::count}}
$define${{Shared::inc}}
$define${{Shared::Inner::flag}}]]></text>
</file>
</model>
"#
    )
}

fn blinky_model(path: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="SMs">
<class name="Blinky">
    <attribute name="ticks" type="u32" visibility="private"/>
    <statechart evt="BlinkyEvt">
        <initial target="idle"/>
        <state name="idle">
            <entry><![CDATA[self.ticks += 1;]]></entry>
            <tran trig="START" target="running"/>
        </state>
        <state name="running">
            <tran trig="STOP" target="idle"/>
        </state>
    </statechart>
</class>
</package>
<file path="{path}">
    <text><![CDATA[{body}]]></text>
</file>
</model>
"#
    )
}

#[test]
fn generated_blocks_have_centered_comment_banners() {
    let assert_banner = |line: &str, label: &str, fill: char| {
        assert_eq!(
            line.chars().count(),
            78,
            "banner width for `{label}`: {line}"
        );
        let label_start = line.find(label).expect("label position");
        let left_fill = line[..label_start].chars().filter(|c| *c == fill).count();
        let right_fill = line[label_start + label.len()..]
            .chars()
            .filter(|c| *c == fill)
            .count();
        assert!(
            left_fill.abs_diff(right_fill) <= 1,
            "banner label is not centered for `{label}`: {line}"
        );
    };
    for (lang, body, labels) in [
        (
            Language::C,
            "$declare${SMs::Blinky}\n$define${SMs::Blinky}",
            ["$declare${SMs::Blinky}", "$define${SMs::Blinky}"],
        ),
        (
            Language::Rust,
            "$declare_class${SMs::Blinky}\n$define_sm${SMs::Blinky}",
            ["$declare_class${SMs::Blinky}", "$define_sm${SMs::Blinky}"],
        ),
    ] {
        let model = blinky_model("gen/blinky", body);
        let files = generate_files(&model, lang).expect("generate");
        let content = &files[0].content;
        for label in labels {
            let mut lines = content.lines();
            let open = lines
                .find(|line| line.starts_with("// v") && line.contains(label))
                .unwrap_or_else(|| panic!("missing opening banner for `{label}` in:\n{content}"));
            let close = lines
                .find(|line| line.starts_with("// ^") && line.contains(label))
                .unwrap_or_else(|| panic!("missing closing banner for `{label}` in:\n{content}"));
            assert_banner(open, label, 'v');
            assert_banner(close, label, '^');
        }
    }
}

#[test]
fn generates_c_state_machine_from_template() {
    let model = blinky_model(
        "gen/blinky.c",
        "$declare${SMs::Blinky}\n$define${SMs::Blinky}",
    );
    let files = generate_files(&model, Language::C).expect("generate C");
    assert_eq!(files.len(), 1);
    let content = &files[0].content;
    for expected in [
        "typedef struct Blinky {",
        "SM_HsmState SM_HSM_ROM Blinky_idle;",
        "case START_SIG:",
        "return _SM_TRAN(&Blinky_running);",
    ] {
        assert!(
            content.contains(expected),
            "missing `{expected}` in:\n{content}"
        );
    }
}

#[test]
fn generates_rust_state_machine_from_template() {
    let model = blinky_model(
        "gen/blinky.rs",
        "$declare_class${SMs::Blinky}\n$define_sm${SMs::Blinky}",
    );
    let problems: Vec<_> = check(&model)
        .into_iter()
        .filter(|p| p.sev == qmodel_core::xml::Severity::Error)
        .collect();
    assert!(
        problems.is_empty(),
        "fixture model must be valid: {:?}",
        problems
    );

    let files = generate_files(&model, Language::Rust).expect("generate Rust");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "gen/blinky.rs");
    let content = &files[0].content;
    for expected in [
        "pub struct Blinky {",
        "ticks: u32,",
        "impl HsmTrait for Blinky {",
        "type Event = BlinkyEvt;",
        "BlinkyEvt::START_SIG => {",
        "HsmStateRet::SM_TRANSITION(&Blinky_running)",
        "BlinkyEvt::STOP_SIG => {",
        "HsmStateRet::SM_TRANSITION(&Blinky_idle)",
        "self.ticks += 1;",
    ] {
        assert!(
            content.contains(expected),
            "missing `{expected}` in:\n{content}"
        );
    }
}

#[test]
fn generates_c_package_attributes_and_operations() {
    let model = package_model("gen/package.h", "C", "uint8_t");
    let files = generate_files(&model, Language::C).expect("generate C package members");
    let content = &files[0].content;
    for expected in [
        "extern uint8_t count;",
        "uint8_t inc(uint8_t v);",
        "static bool flag;",
        "uint8_t count = 42;",
        "uint8_t inc(uint8_t v) {",
        "    return v + 1;",
        "static bool flag = true;",
    ] {
        assert!(
            content.contains(expected),
            "missing `{expected}` in:\n{content}"
        );
    }
}

#[test]
fn generates_rust_package_attributes_and_operations() {
    let model = package_model("gen/package.rs", "Rust", "u32");
    let files = generate_files(&model, Language::Rust).expect("generate Rust package members");
    let content = &files[0].content;
    for expected in [
        "pub static count: u32 = 42;",
        "pub fn inc(v: u32) -> u32 {",
        "    return v + 1;",
        "static flag: bool = true;",
    ] {
        assert!(
            content.contains(expected),
            "missing `{expected}` in:\n{content}"
        );
    }
    assert!(
        !content.contains("pub static flag"),
        "private attribute must stay private:\n{content}"
    );
}

#[test]
fn package_member_directives_require_unique_object_reference() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Shared">
    <attribute name="same" type="int"/>
    <operation name="same" type="void"><code><![CDATA[]]></code></operation>
</package>
<file path="gen/ambiguous.rs">
    <text><![CDATA[$declare${Shared::same}]]></text>
</file>
</model>
"#;
    let err = generate_files(model, Language::Rust).expect_err("duplicate leaf must be ambiguous");
    assert!(
        err.contains("ambiguous") && err.contains("Shared::same"),
        "{err}"
    );
}

#[test]
fn specialized_class_directive_rejects_package_member() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="Shared">
    <attribute name="count" type="uint8_t"/>
</package>
<file path="gen/bad.c">
    <text><![CDATA[$declare_class${Shared::count}]]></text>
</file>
</model>
"#;
    let err = generate_files(model, Language::C).expect_err("package attribute is not a class");
    assert!(
        err.contains("not a class") && err.contains("Shared::count"),
        "{err}"
    );
}

#[test]
fn package_operation_definition_requires_code() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="Shared">
    <operation name="inc" type="uint8_t"><param name="v" type="uint8_t"/></operation>
</package>
<file path="gen/bad.c">
    <text><![CDATA[$define${Shared::inc}]]></text>
</file>
</model>
"#;
    let err = generate_files(model, Language::C).expect_err("empty operation code must fail");
    assert!(
        err.contains("Shared::inc") && err.contains("<code>"),
        "{err}"
    );
}

#[test]
fn rejects_unknown_class_reference() {
    let model = blinky_model("gen/bad.rs", "$define_sm${SMs::Missing}");
    let err = generate_files(&model, Language::Rust).expect_err("unknown class must fail");
    assert!(err.contains("SMs::Missing"), "{err}");
}

#[test]
fn generates_c_class_operations_in_class_directives() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="AOs">
<class name="Pelican" super="QActive">
    <attribute name="flashCtr" type="uint8_t" visibility="private"/>
    <operation name="ctor" type="void" visibility="public">
        <param name="init" type="uint8_t"/>
        <code><![CDATA[
me->flashCtr = init;
        ]]></code>
    </operation>
    <operation name="isFlashOn" type="bool" visibility="private" receiver="ref">
        <code><![CDATA[
return (me->flashCtr & 1U) == 0U;
        ]]></code>
    </operation>
</class>
</package>
<file path="gen/pelican.h">
    <text><![CDATA[$declare_class${AOs::Pelican}]]></text>
</file>
<file path="gen/pelican.c">
    <text><![CDATA[$define_class${AOs::Pelican}]]></text>
</file>
</model>
"#;
    let files = generate_files(model, Language::C).expect("generate C class");
    assert_eq!(files.len(), 2);
    let header = &files[0].content;
    for expected in [
        "typedef struct Pelican {",
        "uint8_t flashCtr;",
        "void Pelican_ctor(Pelican * const me, uint8_t init);",
        "static bool Pelican_isFlashOn(Pelican const * const me);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in:\n{header}"
        );
    }
    let source = &files[1].content;
    for expected in [
        "void Pelican_ctor(Pelican * const me, uint8_t init) {",
        "me->flashCtr = init;",
        "static bool Pelican_isFlashOn(Pelican const * const me) {",
        "return (me->flashCtr & 1U) == 0U;",
    ] {
        assert!(
            source.contains(expected),
            "missing `{expected}` in:\n{source}"
        );
    }
}

#[test]
fn generates_rust_class_operations_in_class_directives() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="AOs">
<class name="Counter">
    <attribute name="value" type="u32" visibility="private"/>
    <operation name="bump" type="void" visibility="public">
        <param name="by" type="u32"/>
        <code><![CDATA[
self.value += by;
        ]]></code>
    </operation>
    <operation name="read" type="u32" visibility="private" receiver="ref">
        <code><![CDATA[
self.value
        ]]></code>
    </operation>
</class>
</package>
<file path="gen/counter.rs">
    <text><![CDATA[$declare_class${AOs::Counter}
$define_class${AOs::Counter}]]></text>
</file>
</model>
"#;
    let files = generate_files(model, Language::Rust).expect("generate Rust class");
    let content = &files[0].content;
    for expected in [
        "pub struct Counter {",
        "value: u32,",
        "impl Counter {",
        "pub fn bump(&mut self, by: u32) {",
        "self.value += by;",
        "fn read(&self) -> u32 {",
        "self.value",
    ] {
        assert!(
            content.contains(expected),
            "missing `{expected}` in:\n{content}"
        );
    }
}

#[test]
fn class_operations_support_receiver_modes() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="AOs">
<class name="SmHsmTst">
    <attribute name="value" type="u32" visibility="private"/>
    <operation name="new" type="Self" visibility="public" receiver="none">
        <code><![CDATA[
Self { value: 0 }
        ]]></code>
    </operation>
    <operation name="read" type="u32" visibility="public" receiver="ref">
        <code><![CDATA[
self.value
        ]]></code>
    </operation>
    <operation name="into_trace" type="String" visibility="public" receiver="value">
        <code><![CDATA[
String::new()
        ]]></code>
    </operation>
    <operation name="bump" type="void" visibility="public">
        <code><![CDATA[
self.value += 1;
        ]]></code>
    </operation>
</class>
</package>
<file path="gen/smhsmtst.h">
    <text><![CDATA[$declare_class${AOs::SmHsmTst}]]></text>
</file>
<file path="gen/smhsmtst.c">
    <text><![CDATA[$define_class${AOs::SmHsmTst}]]></text>
</file>
<file path="gen/smhsmtst.rs">
    <text><![CDATA[$declare_class${AOs::SmHsmTst}
$define_class${AOs::SmHsmTst}]]></text>
</file>
</model>
"#;
    let c_files = generate_files(model, Language::C).expect("generate C class");
    let header = &c_files[0].content;
    for expected in [
        "Self SmHsmTst_new(void);",
        "u32 SmHsmTst_read(SmHsmTst const * const me);",
        "String SmHsmTst_into_trace(SmHsmTst * const me);",
        "void SmHsmTst_bump(SmHsmTst * const me);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in:\n{header}"
        );
    }
    let source = &c_files[1].content;
    for expected in [
        "Self SmHsmTst_new(void) {",
        "u32 SmHsmTst_read(SmHsmTst const * const me) {",
        "String SmHsmTst_into_trace(SmHsmTst * const me) {",
        "void SmHsmTst_bump(SmHsmTst * const me) {",
    ] {
        assert!(
            source.contains(expected),
            "missing `{expected}` in:\n{source}"
        );
    }

    let rust_files = generate_files(model, Language::Rust).expect("generate Rust class");
    let rust = rust_files
        .iter()
        .map(|f| f.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "pub fn new() -> Self {",
        "pub fn read(&self) -> u32 {",
        "pub fn into_trace(self) -> String {",
        "pub fn bump(&mut self) {",
    ] {
        assert!(
            rust.contains(expected),
            "missing `{expected}` in:\n{rust}"
        );
    }
}

#[test]
fn rejects_invalid_receivers_and_receiver_modifiers() {
    for receiver in ["self", "mut", "value_ref"] {
        let model = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="AOs">
<class name="Counter">
    <operation name="run" type="void" receiver="{receiver}">
        <code><![CDATA[]]></code>
    </operation>
</class>
</package>
<file path="gen/counter.rs">
    <text><![CDATA[$define_class${{AOs::Counter}}]]></text>
</file>
</model>
"#
        );
        let err = generate_files(&model, Language::Rust).expect_err(receiver);
        assert!(err.contains("invalid receiver"), "{receiver}: {err}");
    }

    for modifier in ["const", "static", "move"] {
        let model = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="AOs">
<class name="Counter">
    <operation name="run" type="void" modifiers="{modifier}">
        <code><![CDATA[]]></code>
    </operation>
</class>
</package>
<file path="gen/counter.rs">
    <text><![CDATA[$define_class${{AOs::Counter}}]]></text>
</file>
</model>
"#
        );
        let err = generate_files(&model, Language::Rust).expect_err(modifier);
        assert!(
            err.contains("use receiver attribute"),
            "{modifier}: {err}"
        );
    }
}

#[test]
fn class_attribute_and_operation_may_share_name() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="AOs">
<class name="SmHsmTst">
    <attribute name="init" type="VC_Handler" visibility="private"/>
    <attribute name="dispatch" type="VC_Handler" visibility="private"/>
    <operation name="init" type="void" visibility="private">
        <code><![CDATA[// noop]]></code>
    </operation>
    <operation name="dispatch" type="void" visibility="private">
        <code><![CDATA[// noop]]></code>
    </operation>
</class>
</package>
<file path="gen/smhsmtst.h">
    <text><![CDATA[$declare_class${AOs::SmHsmTst}]]></text>
</file>
<file path="gen/smhsmtst.c">
    <text><![CDATA[$define_class${AOs::SmHsmTst}]]></text>
</file>
</model>
"#;
    let problems: Vec<_> = check(model)
        .into_iter()
        .filter(|p| p.sev == qmodel_core::xml::Severity::Error)
        .collect();
    assert!(
        problems.is_empty(),
        "attribute and operation may share a name: {problems:?}"
    );

    let c_files = generate_files(model, Language::C).expect("generate C class members");
    let header = &c_files[0].content;
    for expected in [
        "VC_Handler init;",
        "VC_Handler dispatch;",
        "static void SmHsmTst_init(SmHsmTst * const me);",
        "static void SmHsmTst_dispatch(SmHsmTst * const me);",
    ] {
        assert!(
            header.contains(expected),
            "missing `{expected}` in:\n{header}"
        );
    }

    let rust_files = generate_files(model, Language::Rust).expect("generate Rust class members");
    let content = rust_files
        .iter()
        .map(|f| f.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "init: VC_Handler,",
        "dispatch: VC_Handler,",
        "fn init(&mut self) {",
        "fn dispatch(&mut self) {",
    ] {
        assert!(
            content.contains(expected),
            "missing `{expected}` in:\n{content}"
        );
    }
}

#[test]
fn duplicate_attribute_and_duplicate_operation_are_still_rejected() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="AOs">
<class name="Sample">
    <attribute name="same" type="int"/>
    <attribute name="same" type="int"/>
    <operation name="run" type="void"><code><![CDATA[// noop]]></code></operation>
    <operation name="run" type="void"><code><![CDATA[// noop]]></code></operation>
</class>
</package>
</model>
"#;
    let errors: Vec<String> = check(model)
        .into_iter()
        .filter(|p| p.sev == qmodel_core::xml::Severity::Error)
        .map(|p| p.msg)
        .collect();
    assert!(
        errors.iter().any(|m| m.contains("duplicate attribute \"same\"")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|m| m.contains("duplicate operation \"run\"")),
        "{errors:?}"
    );
}

#[test]
fn visibility_and_modifiers_are_orthogonal_in_c() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="Shared">
    <attribute name="shared" type="uint32_t" visibility="public" modifiers="const">
        <code><![CDATA[1]]></code>
    </attribute>
    <attribute name="hidden" type="uint32_t" visibility="private" modifiers="mut">
        <code><![CDATA[2]]></code>
    </attribute>
    <operation name="helper" type="void" visibility="public" modifiers="inline">
        <code><![CDATA[return;]]></code>
    </operation>
</package>
<package name="AOs">
<class name="Counter" visibility="private">
    <attribute name="value" type="uint32_t" visibility="public"/>
    <operation name="read" type="uint32_t" visibility="public" receiver="ref" modifiers="inline">
        <code><![CDATA[return me->value;]]></code>
    </operation>
    <operation name="reset" type="void" visibility="private">
        <code><![CDATA[me->value = 0;]]></code>
    </operation>
</class>
</package>
<file path="gen/decl.h">
    <text><![CDATA[$declare${Shared::shared}
$declare${Shared::hidden}
$declare${Shared::helper}
$declare_class${AOs::Counter}]]></text>
</file>
<file path="gen/def.c">
    <text><![CDATA[$define${Shared::shared}
$define${Shared::hidden}
$define${Shared::helper}
$define_class${AOs::Counter}]]></text>
</file>
</model>
"#;
    let problems: Vec<_> = check(model)
        .into_iter()
        .filter(|p| p.sev == qmodel_core::xml::Severity::Error)
        .collect();
    assert!(problems.is_empty(), "fixture must be valid: {problems:?}");

    let files = generate_files(model, Language::C).expect("generate C");
    let decl = &files[0].content;
    for expected in [
        "extern const uint32_t shared;",
        "static uint32_t hidden;",
        "inline void helper(void);",
        "inline uint32_t Counter_read(Counter const * const me);",
        "static void Counter_reset(Counter * const me);",
    ] {
        assert!(
            decl.contains(expected),
            "missing `{expected}` in:\n{decl}"
        );
    }
    let def = &files[1].content;
    for expected in [
        "const uint32_t shared = 1;",
        "static uint32_t hidden = 2;",
        "inline void helper(void) {",
        "inline uint32_t Counter_read(Counter const * const me) {",
        "static void Counter_reset(Counter * const me) {",
    ] {
        assert!(def.contains(expected), "missing `{expected}` in:\n{def}");
    }
}

#[test]
fn visibility_and_modifiers_are_orthogonal_in_rust() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Shared">
    <attribute name="shared" type="u32" visibility="public" modifiers="const">
        <code><![CDATA[1]]></code>
    </attribute>
    <attribute name="hidden" type="u32" visibility="private" modifiers="mut">
        <code><![CDATA[2]]></code>
    </attribute>
    <operation name="helper" type="u32" visibility="public" modifiers="const inline">
        <code><![CDATA[1]]></code>
    </operation>
</package>
<package name="AOs">
<class name="Counter" visibility="private">
    <attribute name="value" type="u32" visibility="public"/>
    <operation name="read" type="u32" visibility="public" receiver="ref" modifiers="inline">
        <code><![CDATA[self.value]]></code>
    </operation>
    <operation name="reset" type="void" visibility="private">
        <code><![CDATA[self.value = 0;]]></code>
    </operation>
</class>
</package>
<file path="gen/decl.rs">
    <text><![CDATA[$declare${Shared::shared}
$declare${Shared::hidden}
$declare${Shared::helper}
$declare_class${AOs::Counter}]]></text>
</file>
<file path="gen/def.rs">
    <text><![CDATA[$define${Shared::shared}
$define${Shared::hidden}
$define${Shared::helper}
$define_class${AOs::Counter}]]></text>
</file>
</model>
"#;
    let problems: Vec<_> = check(model)
        .into_iter()
        .filter(|p| p.sev == qmodel_core::xml::Severity::Error)
        .collect();
    assert!(problems.is_empty(), "fixture must be valid: {problems:?}");

    let files = generate_files(model, Language::Rust).expect("generate Rust");
    let decl = &files[0].content;
    for expected in ["struct Counter {", "    pub value: u32,"] {
        assert!(
            decl.contains(expected),
            "missing `{expected}` in:\n{decl}"
        );
    }
    assert!(
        !decl.contains("pub struct Counter"),
        "private class must not be pub:\n{decl}"
    );
    let def = &files[1].content;
    for expected in [
        "pub const shared: u32 = 1;",
        "static mut hidden: u32 = 2;",
        "#[inline]\npub const fn helper() -> u32 {",
        "    #[inline]\n    pub fn read(&self) -> u32 {",
        "    fn reset(&mut self) {",
    ] {
        assert!(def.contains(expected), "missing `{expected}` in:\n{def}");
    }
}

#[test]
fn rejects_unknown_conflicting_and_inapplicable_modifiers() {
    let model = |modifiers: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="Shared">
    <attribute name="value" type="uint32_t" modifiers="{modifiers}">
        <code><![CDATA[1]]></code>
    </attribute>
</package>
<file path="gen/value.c">
    <text><![CDATA[$define${{Shared::value}}]]></text>
</file>
</model>
"#
        )
    };
    for (modifiers, needle) in [
        ("static", "modifier `static` is not supported"),
        ("const mut", "conflicting modifiers `const` and `mut`"),
        ("inline", "modifier `inline` is not supported"),
    ] {
        let err = generate_files(&model(modifiers), Language::C).expect_err(modifiers);
        assert!(err.contains(needle), "{modifiers}: {err}");
    }
}

fn ticker_model(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="SMs">
<class name="Ticker">
    <attribute name="ticks" type="u32" visibility="private"/>
    <operation name="tick" type="void" visibility="public">
        <code><![CDATA[
/* tick */
        ]]></code>
    </operation>
    <statechart evt="TickerEvt">
        <initial target="idle"/>
        <state name="idle">
            <tran trig="GO" target="run"/>
        </state>
        <state name="run"/>
    </statechart>
</class>
</package>
<file path="gen/ticker.cs">
    <text><![CDATA[{body}]]></text>
</file>
</model>
"#
    )
}

#[test]
fn generic_class_directives_include_class_and_sm_generation() {
    let model = ticker_model("$declare${SMs::Ticker}\n$define${SMs::Ticker}");

    let c = generate_files(&model, Language::C).expect("generate C class");
    let c = &c[0].content;
    for expected in [
        "void Ticker_tick(Ticker * const me);",
        "void Ticker_tick(Ticker * const me) {",
        "SM_HSM_ROM Ticker_idle",
        "TickerEvt",
    ] {
        assert!(c.contains(expected), "missing `{expected}` in:\n{c}");
    }

    let rust = generate_files(&model, Language::Rust).expect("generate Rust class");
    let rust = &rust[0].content;
    for expected in [
        "impl Ticker {",
        "pub fn tick(&mut self) {",
        "impl HsmTrait for Ticker {",
        "type Event = TickerEvt;",
    ] {
        assert!(rust.contains(expected), "missing `{expected}` in:\n{rust}");
    }
}

#[test]
fn define_sm_does_not_emit_class_operations() {
    let model = ticker_model("$define_sm${SMs::Ticker}");
    let files = generate_files(&model, Language::C).expect("generate C SM");
    let content = &files[0].content;
    assert!(content.contains("SM_HsmState SM_HSM_ROM Ticker_idle ="));
    assert!(
        !content.contains("Ticker_tick"),
        "define_sm must stay state-machine-only:\n{content}"
    );
}

#[test]
fn package_path_cannot_be_used_as_object_reference() {
    for directive in ["$declare${Shared}", "$define${Shared}"] {
        let model = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="Shared">
    <attribute name="count" type="uint32_t"><code><![CDATA[0]]></code></attribute>
</package>
<file path="gen/bad.c">
    <text><![CDATA[{directive}]]></text>
</file>
</model>
"#
        );
        let err = generate_files(&model, Language::C).expect_err("package path must be illegal");
        assert!(
            err.contains("package Shared")
                && err.contains("cannot be declared or defined directly"),
            "{err}"
        );
    }
}

#[test]
fn class_attribute_order_is_preserved_for_sm_hsm_members() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="C">
<package name="SMs">
<class name="Ctx">
    <attribute name="first" type="u32"/>
    <attribute name="hsm" type="SM_Hsm"/>
    <attribute name="last" type="u32"/>
    <statechart evt="CtxEvt">
        <initial target="idle"/>
        <state name="idle"/>
    </statechart>
</class>
</package>
<file path="gen/ctx.c">
    <text><![CDATA[$declare_class${SMs::Ctx}]]></text>
</file>
</model>
"#;
    let c = generate_files(model, Language::C).expect("generate C");
    let c = &c[0].content;
    let first = c.find("first;").expect("first member");
    let hsm = c.find("SM_Hsm hsm;").expect("hsm member");
    let last = c.find("last;").expect("last member");
    assert!(first < hsm && hsm < last, "C member order changed:\n{c}");

    let rust = generate_files(model, Language::Rust).expect("generate Rust");
    let rust = &rust[0].content;
    let first = rust.find("first: u32,").expect("first field");
    let hsm = rust.find("hsm: SM_Hsm,").expect("hsm field");
    let last = rust.find("last: u32,").expect("last field");
    assert!(first < hsm && hsm < last, "Rust field order changed:\n{rust}");
}

#[test]
fn class_operation_definition_requires_code() {
    let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="AOs">
<class name="Counter">
    <operation name="bump" type="void"/>
</class>
</package>
<file path="gen/bad.rs">
    <text><![CDATA[$define_class${AOs::Counter}]]></text>
</file>
</model>
"#;
    let err = generate_files(model, Language::Rust).expect_err("class operation needs code");
    assert!(
        err.contains("Counter::bump") && err.contains("<code>"),
        "{err}"
    );
}

#[test]
fn removed_ao_directives_are_rejected() {
    for (directive, replacement) in [
        ("$declare_ao${AOs::Counter}", "$declare_class"),
        ("$define_ao${AOs::Counter}", "$define_class"),
    ] {
        let model = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="AOs">
<class name="Counter">
    <operation name="bump" type="void"><code><![CDATA[]]></code></operation>
</class>
</package>
<file path="gen/bad.rs">
    <text><![CDATA[{directive}]]></text>
</file>
</model>
"#
        );
        let err = generate_files(&model, Language::Rust).expect_err("_ao directive must be rejected");
        assert!(
            err.contains("unsupported directive") && err.contains(replacement),
            "{err}"
        );
    }
}
