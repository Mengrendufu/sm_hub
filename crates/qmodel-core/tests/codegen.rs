use qmodel_core::check;
use qmodel_core::codegen::{Language, generate_files};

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
fn generates_rust_state_machine_from_template() {
    let model = blinky_model("gen/blinky.rs", "$declare_ao${SMs::Blinky}\n$define_sm${SMs::Blinky}");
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
        assert!(content.contains(expected), "missing `{expected}` in:\n{content}");
    }
}

#[test]
fn generates_c_state_machine_from_template() {
    let model = blinky_model("gen/blinky.c", "$declare${SMs::Blinky}\n$define${SMs::Blinky}");
    let files = generate_files(&model, Language::C).expect("generate C");
    assert_eq!(files.len(), 1);
    let content = &files[0].content;
    for expected in [
        "typedef struct Blinky {",
        "SM_HsmState SM_HSM_ROM Blinky_idle;",
        "case START_SIG:",
        "return _SM_TRAN(&Blinky_running);",
    ] {
        assert!(content.contains(expected), "missing `{expected}` in:\n{content}");
    }
}

#[test]
fn rejects_unknown_class_reference() {
    let model = blinky_model("gen/bad.rs", "$define_sm${SMs::Missing}");
    let err = generate_files(&model, Language::Rust).expect_err("unknown class must fail");
    assert!(err.contains("SMs::Missing"), "{err}");
}
