//! Development helper for sm_hub's own models.
//!
//! `cargo run -p xtask -- check` validates models/*.qmodel and models/*.umodel.
//! `cargo run -p xtask -- gen` regenerates the Rust files declared in the models
//! (the model's <file path> is resolved relative to the model directory, exactly
//! like rs_statechart's Generate button).

use qmodel_core::codegen::{Language, generate_files};
use qmodel_core::xml;
use std::path::PathBuf;

fn models_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models")
}

fn files_with_ext(ext: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(models_dir())
        .expect("read models dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some(ext))
        .collect();
    files.sort();
    files
}

fn print_problem(name: &str, error: bool, line: usize, msg: &str, ok: &mut bool) {
    let sev = if error { "error" } else { "warn " };
    println!("{} {}:{}: {}", sev, name, line, msg);
    if error {
        *ok = false;
    }
}

fn cmd_check() -> bool {
    let mut ok = true;
    for path in files_with_ext("qmodel") {
        let text = std::fs::read_to_string(&path).expect("read model");
        let problems = qmodel_core::check(&text);
        let name = path.file_name().unwrap().to_string_lossy();
        if problems.is_empty() {
            println!("ok   {}", name);
        } else {
            for p in &problems {
                let error = p.sev == xml::Severity::Error;
                print_problem(&name, error, p.line, &p.msg, &mut ok);
            }
        }
    }
    for path in files_with_ext("umodel") {
        let text = std::fs::read_to_string(&path).expect("read model");
        let problems = umodel_core::check(&text);
        let name = path.file_name().unwrap().to_string_lossy();
        if problems.is_empty() {
            println!("ok   {}", name);
        } else {
            for p in &problems {
                let error = p.sev == umodel_core::xml::Severity::Error;
                print_problem(&name, error, p.line, &p.msg, &mut ok);
            }
        }
    }
    ok
}

fn cmd_gen() -> bool {
    let dir = models_dir();
    let mut ok = true;
    for path in files_with_ext("qmodel") {
        let text = std::fs::read_to_string(&path).expect("read model");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        match generate_files(&text, Language::Rust) {
            Ok(files) => {
                for f in files {
                    let out = dir.join(&f.path);
                    if let Some(parent) = out.parent() {
                        std::fs::create_dir_all(parent).expect("mkdir");
                    }
                    if out.exists() {
                        let mut perms = std::fs::metadata(&out).expect("meta").permissions();
                        perms.set_readonly(false);
                        let _ = std::fs::set_permissions(&out, perms);
                    }
                    std::fs::write(&out, &f.content).expect("write generated");
                    let mut perms = std::fs::metadata(&out).expect("meta").permissions();
                    perms.set_readonly(true);
                    let _ = std::fs::set_permissions(&out, perms);
                    println!("gen  {} -> {}", name, out.display());
                }
            }
            Err(e) => {
                println!("error {}: {}", name, e);
                ok = false;
            }
        }
    }
    ok
}

fn main() {
    let cmd = std::env::args().nth(1).unwrap_or_else(|| "gen".to_string());
    let ok = match cmd.as_str() {
        "check" => cmd_check(),
        "gen" => cmd_gen(),
        other => {
            eprintln!("usage: xtask [gen|check] (got {})", other);
            false
        }
    };
    if !ok {
        std::process::exit(1);
    }
}
