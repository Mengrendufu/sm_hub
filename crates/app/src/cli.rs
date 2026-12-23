//! Headless CLI entry adapter.
//!
//! Parses process arguments and translates CLI invocations into existing
//! `CommandRouter` commands and read-only projections. It never parses model
//! text, reads or writes model files directly, or initializes GPUI.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::application::backend_runtime::CommandRouter;
use crate::application::contracts::{CodegenLanguage, Command};
use crate::application::model_core::{DiagnosticSeverity, ModelDiagnostic};

const USAGE: &str = "usage:
  sm_hub check <MODEL>...
  sm_hub generate <MODEL> [--language c|rust]
  sm_hub help";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliInvocation {
    Check {
        paths: Vec<PathBuf>,
    },
    Generate {
        model: PathBuf,
        language: Option<CodegenLanguage>,
    },
    Help,
}

/// Whether `args` (excluding argv[0]) should enter CLI mode instead of launching
/// the graphical application.
pub fn is_cli_invocation(args: &[OsString]) -> bool {
    let Some(first) = args.first() else {
        return false;
    };
    match first.to_str() {
        Some("check" | "generate" | "help" | "--help" | "-h") => true,
        Some(value) => value.starts_with('-'),
        None => first.to_string_lossy().starts_with('-'),
    }
}

pub fn parse_args(args: &[OsString]) -> Result<CliInvocation, String> {
    let Some(first) = args.first() else {
        return Err("missing command".to_string());
    };
    let Some(command) = first.to_str() else {
        return Err(format!("unknown command `{}`", first.to_string_lossy()));
    };
    match command {
        "help" | "--help" | "-h" => Ok(CliInvocation::Help),
        "check" => parse_check(&args[1..]),
        "generate" => parse_generate(&args[1..]),
        _ if command.starts_with('-') => Err(format!("unknown option `{command}`")),
        _ => Err(format!("unknown command `{command}`")),
    }
}

pub fn run(args: &[OsString], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let invocation = match parse_args(args) {
        Ok(invocation) => invocation,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            let _ = writeln!(err, "{USAGE}");
            return 2;
        }
    };
    match invocation {
        CliInvocation::Help => {
            let _ = writeln!(out, "{USAGE}");
            0
        }
        CliInvocation::Check { paths } => run_check(&paths, out, err),
        CliInvocation::Generate { model, language } => run_generate(&model, language, out, err),
    }
}

fn parse_check(args: &[OsString]) -> Result<CliInvocation, String> {
    let mut paths = Vec::new();
    let mut end_of_options = false;
    for arg in args {
        if !end_of_options {
            match arg.to_str() {
                Some("--") => {
                    end_of_options = true;
                    continue;
                }
                Some("--help" | "-h") => return Ok(CliInvocation::Help),
                _ => {}
            }
            if starts_with_dash(arg) {
                return Err(format!("unknown option `{}`", arg.to_string_lossy()));
            }
        }
        paths.push(PathBuf::from(arg));
    }
    if paths.is_empty() {
        return Err("`check` requires at least one model path".to_string());
    }
    Ok(CliInvocation::Check { paths })
}

fn parse_generate(args: &[OsString]) -> Result<CliInvocation, String> {
    let mut model: Option<PathBuf> = None;
    let mut language: Option<CodegenLanguage> = None;
    let mut end_of_options = false;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if !end_of_options {
            if arg.to_str() == Some("--") {
                end_of_options = true;
                index += 1;
                continue;
            }
            if matches!(arg.to_str(), Some("--help" | "-h")) {
                return Ok(CliInvocation::Help);
            }
            if let Some(value) = arg.to_str().and_then(|s| s.strip_prefix("--language=")) {
                language = Some(parse_language(value)?);
                index += 1;
                continue;
            }
            if arg.to_str() == Some("--language") {
                let Some(value) = args.get(index + 1) else {
                    return Err("missing value for `--language`".to_string());
                };
                let value = value
                    .to_str()
                    .ok_or_else(|| "invalid language for `--language`".to_string())?;
                language = Some(parse_language(value)?);
                index += 2;
                continue;
            }
            if starts_with_dash(arg) {
                return Err(format!("unknown option `{}`", arg.to_string_lossy()));
            }
        }
        if model.is_some() {
            return Err("`generate` accepts exactly one model path".to_string());
        }
        model = Some(PathBuf::from(arg));
        index += 1;
    }
    let Some(model) = model else {
        return Err("`generate` requires a model path".to_string());
    };
    Ok(CliInvocation::Generate { model, language })
}

fn starts_with_dash(arg: &OsString) -> bool {
    match arg.to_str() {
        Some(value) => value.starts_with('-'),
        None => arg.to_string_lossy().starts_with('-'),
    }
}

fn parse_language(value: &str) -> Result<CodegenLanguage, String> {
    if value.eq_ignore_ascii_case("c") {
        Ok(CodegenLanguage::C)
    } else if value.eq_ignore_ascii_case("rust") {
        Ok(CodegenLanguage::Rust)
    } else {
        Err(format!("invalid language `{value}` (expected c or rust)"))
    }
}

fn run_check(paths: &[PathBuf], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut ok = true;
    for path in paths {
        let mut router = CommandRouter::new();
        if let Err(message) = router.dispatch(Command::OpenModel(path.clone())) {
            let _ = writeln!(err, "error: {}: {message}", path.display());
            ok = false;
            continue;
        }
        let display = router.display_projection();
        if display.diagnostics.is_empty() {
            let _ = writeln!(out, "ok   {}", path.display());
        } else if write_diagnostics(out, path, &display.diagnostics) {
            ok = false;
        }
    }
    if ok { 0 } else { 1 }
}

fn run_generate(
    model: &Path,
    language: Option<CodegenLanguage>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let mut router = CommandRouter::new();
    if let Err(message) = router.dispatch(Command::OpenModel(model.to_path_buf())) {
        let _ = writeln!(err, "error: {message}");
        return 1;
    }
    let display = router.display_projection();
    if display
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
    {
        let _ = write_diagnostics(out, model, &display.diagnostics);
        let _ = writeln!(
            err,
            "error: model has validation errors; refusing to generate"
        );
        return 1;
    }
    if let Some(language) = language
        && let Err(message) = router.dispatch(Command::SetCodegenLanguage(language))
    {
        let _ = writeln!(err, "error: {message}");
        return 1;
    }
    if let Err(message) = router.dispatch(Command::GenerateCode {
        pending: Vec::new(),
    }) {
        let _ = writeln!(err, "error: {message}");
        return 1;
    }
    let display = router.display_projection();
    match display.codegen_status {
        Some(status) if !status.is_error => {
            let _ = writeln!(out, "{}", status.message);
            0
        }
        Some(status) => {
            let _ = writeln!(err, "error: {}", status.message);
            1
        }
        None => {
            let _ = writeln!(err, "error: code generation reported no status");
            1
        }
    }
}

fn write_diagnostics(out: &mut dyn Write, path: &Path, diagnostics: &[ModelDiagnostic]) -> bool {
    let mut has_error = false;
    for diagnostic in diagnostics {
        let is_error = diagnostic.severity == DiagnosticSeverity::Error;
        let label = if is_error { "error" } else { "warn " };
        let _ = writeln!(
            out,
            "{label} {}:{}: {}",
            path.display(),
            diagnostic.line,
            diagnostic.message
        );
        has_error |= is_error;
    }
    has_error
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    const CLEAN_MODEL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<model format=\"qmodel-1\" framework=\"qpc\" codegen=\"Rust\"/>\n";

    const BAD_REF_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
    <initial target="idle"/>
    <state name="idle">
        <tran trig="START" target="missing"/>
    </state>
</statechart>
</class>
</package>
</model>
"#;

    const RUST_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
    <attribute name="mode" type="u8"/>
    <statechart evt="FlowEvt">
        <initial target="idle"/>
        <state name="idle">
            <tran trig="START" target="running"/>
        </state>
        <state name="running"/>
    </statechart>
</class>
</package>
<file path="gen/flow.rs">
    <text><![CDATA[$define_sm${Demo::Flow}]]></text>
</file>
</model>
"#;

    const C_OVERRIDE_MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
    <attribute name="mode" type="u8"/>
    <statechart evt="FlowEvt">
        <initial target="idle"/>
        <state name="idle">
            <tran trig="START" target="running"/>
        </state>
        <state name="running"/>
    </statechart>
</class>
</package>
<file path="gen/flow.c">
    <text><![CDATA[$define_sm${Demo::Flow}]]></text>
</file>
</model>
"#;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    fn temp_dir() -> PathBuf {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sm_hub_cli_{}_{id}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn clear_readonly_tree(path: &Path) {
        let Ok(meta) = fs::metadata(path) else {
            return;
        };
        if meta.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    clear_readonly_tree(&entry.path());
                }
            }
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }

    fn cleanup(dir: &Path) {
        clear_readonly_tree(dir);
        let _ = fs::remove_dir_all(dir);
    }

    fn run_invocation(args: &[OsString]) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn path_arg(prefix: &str, path: &Path) -> Vec<OsString> {
        let mut values = vec![OsString::from(prefix)];
        values.push(path.as_os_str().to_os_string());
        values
    }

    #[test]
    fn parser_accepts_commands_and_language_forms() {
        assert_eq!(
            parse_args(&args(&["generate", "model.qmodel", "--language", "c"])).unwrap(),
            CliInvocation::Generate {
                model: PathBuf::from("model.qmodel"),
                language: Some(CodegenLanguage::C),
            }
        );
        assert_eq!(
            parse_args(&args(&["generate", "model.qmodel", "--language=rust"])).unwrap(),
            CliInvocation::Generate {
                model: PathBuf::from("model.qmodel"),
                language: Some(CodegenLanguage::Rust),
            }
        );
        assert_eq!(
            parse_args(&args(&["generate", "model.qmodel", "--language", "Rust"])).unwrap(),
            CliInvocation::Generate {
                model: PathBuf::from("model.qmodel"),
                language: Some(CodegenLanguage::Rust),
            }
        );
        assert_eq!(
            parse_args(&args(&["generate", "model.qmodel"])).unwrap(),
            CliInvocation::Generate {
                model: PathBuf::from("model.qmodel"),
                language: None,
            }
        );
        assert_eq!(
            parse_args(&args(&["generate", "--", "--model.qmodel"])).unwrap(),
            CliInvocation::Generate {
                model: PathBuf::from("--model.qmodel"),
                language: None,
            }
        );
        assert_eq!(
            parse_args(&args(&["check", "a.qmodel", "b.umodel"])).unwrap(),
            CliInvocation::Check {
                paths: vec![PathBuf::from("a.qmodel"), PathBuf::from("b.umodel")],
            }
        );
        assert_eq!(
            parse_args(&args(&["check", "--", "-dash.qmodel"])).unwrap(),
            CliInvocation::Check {
                paths: vec![PathBuf::from("-dash.qmodel")],
            }
        );
        for argv in [
            vec!["help"],
            vec!["--help"],
            vec!["-h"],
            vec!["generate", "--help"],
            vec!["check", "--help"],
        ] {
            assert_eq!(parse_args(&args(&argv)).unwrap(), CliInvocation::Help);
        }
    }

    #[test]
    fn parser_rejects_missing_or_invalid_arguments() {
        for argv in [
            vec!["generate"],
            vec!["generate", "--language", "c"],
            vec!["generate", "a.qmodel", "b.qmodel"],
            vec!["generate", "a.qmodel", "--language"],
            vec!["generate", "a.qmodel", "--language", "python"],
            vec!["generate", "a.qmodel", "--language=js"],
            vec!["generate", "a.qmodel", "--unknown"],
            vec!["check"],
            vec!["check", "a.qmodel", "--unknown"],
            vec!["bogus"],
            vec![],
        ] {
            assert!(
                parse_args(&args(&argv)).is_err(),
                "expected usage error for {argv:?}"
            );
        }

        let (code, out, err) = run_invocation(&args(&["generate", "a.qmodel", "--language"]));
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(err.contains("error:"), "{err}");
        assert!(err.contains("usage:"), "{err}");
    }

    #[test]
    fn cli_detection_preserves_plain_paths_for_gui() {
        assert!(!is_cli_invocation(&[]));
        assert!(!is_cli_invocation(&args(&["model.qmodel"])));
        assert!(!is_cli_invocation(&args(&["path/to/model.umodel"])));
        assert!(is_cli_invocation(&args(&["check"])));
        assert!(is_cli_invocation(&args(&["generate"])));
        assert!(is_cli_invocation(&args(&["help"])));
        assert!(is_cli_invocation(&args(&["--help"])));
        assert!(is_cli_invocation(&args(&["-h"])));
        assert!(is_cli_invocation(&args(&["--version"])));
    }

    #[test]
    fn check_reports_clean_and_invalid_models() {
        let dir = temp_dir();
        let clean = dir.join("clean.qmodel");
        fs::write(&clean, CLEAN_MODEL).unwrap();
        let (code, out, err) = run_invocation(&path_arg("check", &clean));
        assert_eq!(code, 0, "err: {err}");
        assert_eq!(out, format!("ok   {}\n", clean.display()));
        assert!(err.is_empty(), "{err}");

        let bad = dir.join("bad.qmodel");
        fs::write(&bad, BAD_REF_MODEL).unwrap();
        let (code, out, err) = run_invocation(&path_arg("check", &bad));
        assert_eq!(code, 1);
        assert!(err.is_empty(), "{err}");
        assert!(
            out.contains(&format!("error {}:", bad.display())),
            "out: {out}"
        );
        assert!(out.contains("unknown target state \"missing\""), "{out}");

        let malformed = dir.join("malformed.qmodel");
        fs::write(
            &malformed,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\">\n<package name=\"P\">\n",
        )
        .unwrap();
        let (code, out, _) = run_invocation(&path_arg("check", &malformed));
        assert_eq!(code, 1);
        assert!(
            out.contains(&format!("error {}:", malformed.display())),
            "out: {out}"
        );

        let mut multiple = vec![OsString::from("check")];
        multiple.push(clean.as_os_str().to_os_string());
        multiple.push(bad.as_os_str().to_os_string());
        let (code, out, _) = run_invocation(&multiple);
        assert_eq!(code, 1);
        assert!(out.contains(&format!("ok   {}", clean.display())), "{out}");
        assert!(out.contains(&format!("error {}:", bad.display())), "{out}");

        cleanup(&dir);
    }

    #[test]
    fn generate_writes_artifact_and_reports_generated_status() {
        let dir = temp_dir();
        let model = dir.join("model.qmodel");
        fs::write(&model, RUST_MODEL).unwrap();
        let (code, out, err) = run_invocation(&path_arg("generate", &model));
        assert_eq!(code, 0, "err: {err}");
        assert!(out.contains("Generated"), "out: {out}");
        assert!(err.is_empty(), "{err}");

        let artifact = dir.join("gen/flow.rs");
        assert!(artifact.exists());
        let content = fs::read_to_string(&artifact).unwrap();
        assert!(content.contains("impl HsmTrait for Flow"), "{content}");
        assert!(fs::metadata(&artifact).unwrap().permissions().readonly());

        cleanup(&dir);
    }

    #[test]
    fn generate_language_override_generates_c_without_modifying_model() {
        let dir = temp_dir();
        let model = dir.join("model.qmodel");
        fs::write(&model, C_OVERRIDE_MODEL).unwrap();
        let mut argv = path_arg("generate", &model);
        argv.extend(args(&["--language", "c"]));
        let (code, out, err) = run_invocation(&argv);
        assert_eq!(code, 0, "err: {err}");
        assert!(out.contains("Generated"), "out: {out}");
        assert!(err.is_empty(), "{err}");

        assert_eq!(fs::read_to_string(&model).unwrap(), C_OVERRIDE_MODEL);
        let artifact = dir.join("gen/flow.c");
        assert!(artifact.exists());
        let content = fs::read_to_string(&artifact).unwrap();
        assert!(
            content.contains("case START_SIG:") || content.contains("_SM_TRAN"),
            "{content}"
        );
        assert!(fs::metadata(&artifact).unwrap().permissions().readonly());

        cleanup(&dir);
    }

    #[test]
    fn generate_refuses_model_with_validation_errors() {
        let dir = temp_dir();
        let model = dir.join("bad.qmodel");
        let bad_with_output = BAD_REF_MODEL.replace(
            "</model>",
            "<file path=\"gen/never.rs\">    <text><![CDATA[$define_sm${Demo::Flow}]]></text></file>\n</model>",
        );
        fs::write(&model, &bad_with_output).unwrap();
        let (code, out, err) = run_invocation(&path_arg("generate", &model));
        assert_eq!(code, 1);
        assert!(out.contains("unknown target state"), "out: {out}");
        assert!(err.contains("error:"), "err: {err}");
        assert!(!dir.join("gen/never.rs").exists());

        cleanup(&dir);
    }
}
