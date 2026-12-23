//! Pure code-generation runtime: writes generated output files and owns the
//! last generation status. No GPUI types or document/window state.

use std::fs;
use std::path::{Component, Path};

use qmodel_core::codegen;

use crate::application::contracts::{CodegenLanguage, CodegenStatus};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodegenReport {
    pub language: CodegenLanguage,
    pub files: Vec<String>,
}

pub struct CodegenRuntime {
    status: Option<CodegenStatus>,
    revision: u64,
}

impl Default for CodegenRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl CodegenRuntime {
    pub fn new() -> Self {
        Self {
            status: None,
            revision: 0,
        }
    }

    pub fn status(&self) -> Option<&CodegenStatus> {
        self.status.as_ref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn clear(&mut self) {
        if self.status.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn record_failure(&mut self, message: &str) {
        self.set_status(CodegenStatus {
            message: format!("Generate failed: {message}"),
            is_error: true,
        });
    }

    pub fn generate(
        &mut self,
        text: &str,
        base_dir: &Path,
        language: CodegenLanguage,
    ) -> Result<CodegenReport, String> {
        match write_generated_files(text, base_dir, language) {
            Ok(files) => {
                let count = files.len();
                self.set_status(CodegenStatus {
                    message: format!(
                        "Generated {count} file(s) (read-only) for {}",
                        language.label()
                    ),
                    is_error: false,
                });
                Ok(CodegenReport { language, files })
            }
            Err(error) => {
                self.record_failure(&error);
                Err(error)
            }
        }
    }

    fn set_status(&mut self, status: CodegenStatus) {
        if self.status.as_ref() != Some(&status) {
            self.status = Some(status);
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

fn core_language(language: CodegenLanguage) -> codegen::Language {
    match language {
        CodegenLanguage::C => codegen::Language::C,
        CodegenLanguage::Rust => codegen::Language::Rust,
    }
}

fn validate_output_path(path: &str) -> Result<(), String> {
    let parsed = Path::new(path);
    let invalid = path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || parsed.is_absolute()
        || parsed
            .components()
            .any(|component| matches!(component, Component::RootDir | Component::Prefix(_)));
    if invalid {
        return Err(format!("invalid output path: {path}"));
    }
    Ok(())
}

fn write_generated_files(
    text: &str,
    base_dir: &Path,
    language: CodegenLanguage,
) -> Result<Vec<String>, String> {
    let files = codegen::generate_files(text, core_language(language))?;
    for file in &files {
        validate_output_path(&file.path)?;
    }
    let mut written = Vec::with_capacity(files.len());
    for file in &files {
        let target = base_dir.join(&file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("mkdir failed for {}: {error}", file.path))?;
        }
        if target.exists() {
            clear_readonly(&target)?;
        }
        fs::write(&target, &file.content)
            .map_err(|error| format!("write failed: {}: {error}", file.path))?;
        set_readonly(&target)
            .map_err(|error| format!("write failed: {}: {error}", file.path))?;
        written.push(file.path.clone());
    }
    Ok(written)
}

#[cfg(windows)]
fn wsl_unc_parts(path: &Path) -> Option<(String, String)> {
    let s = path.to_string_lossy().replace('/', "\\");
    let lower = s.to_lowercase();
    let rest = if let Some(i) = lower.find("wsl.localhost\\") {
        &s[i + "wsl.localhost\\".len()..]
    } else if let Some(i) = lower.find("wsl$\\") {
        &s[i + "wsl$\\".len()..]
    } else {
        return None;
    };
    let mut it = rest.splitn(2, '\\');
    let distro = it.next().unwrap_or("");
    let tail = it.next().unwrap_or("");
    if distro.is_empty() {
        return None;
    }
    let linux = format!("/{}", tail.replace('\\', "/"));
    Some((distro.to_string(), linux))
}

#[cfg(windows)]
fn wsl_cmd(distro: &str, args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("wsl.exe");
    cmd.arg("-d").arg(distro).arg("--");
    for arg in args {
        cmd.arg(arg);
    }
    cmd.creation_flags(0x0800_0000);
    cmd.status()
}

#[cfg(windows)]
fn wsl_chmod(path: &Path, spec: &str) -> Option<Result<(), String>> {
    let (distro, linux) = wsl_unc_parts(path)?;
    match wsl_cmd(&distro, &["chmod", spec, &linux]) {
        Ok(status) if status.success() => Some(Ok(())),
        Ok(status) => Some(Err(format!("wsl chmod {spec} failed ({status})"))),
        Err(error) => Some(Err(format!("wsl chmod failed: {error}"))),
    }
}

fn clear_readonly(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if let Some(result) = wsl_chmod(path, "u+w") {
            return result;
        }
    }
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(_) => return Ok(()),
    };
    let mut perms = meta.permissions();
    if perms.readonly() {
        perms.set_readonly(false);
        fs::set_permissions(path, perms)
            .map_err(|error| format!("clear readonly failed: {error}"))?;
    }
    Ok(())
}

fn set_readonly(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if let Some(result) = wsl_chmod(path, "a-w") {
            return result;
        }
    }
    let meta = fs::metadata(path).map_err(|error| format!("metadata failed: {error}"))?;
    let mut perms = meta.permissions();
    if !perms.readonly() {
        perms.set_readonly(true);
        fs::set_permissions(path, perms)
            .map_err(|error| format!("set readonly failed: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_output_path;

    #[test]
    fn validates_output_paths() {
        assert!(validate_output_path("gen/flow.rs").is_ok());
        assert!(validate_output_path("../crates/model.c").is_ok());
        assert!(validate_output_path("nested/../file.c").is_ok());
        for bad in ["", "/abs/file.c", "gen\\flow.c", "C:\\evil.c", "\\\\server\\share"] {
            assert!(
                validate_output_path(bad).is_err(),
                "expected invalid output path: {bad:?}"
            );
        }
    }
}
