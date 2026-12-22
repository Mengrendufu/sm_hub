use std::fmt;
use std::path::{Path, PathBuf};

use gpui_kit::*;

const DEFAULT_NEW_NAME: &str = "new_model.qmodel";

#[derive(Debug)]
pub enum FilesError {
    DialogUnavailable,
    UnsupportedModelFile(PathBuf),
}

impl fmt::Display for FilesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DialogUnavailable => write!(f, "path dialog unavailable"),
            Self::UnsupportedModelFile(path) => write!(
                f,
                "unsupported model file: {} (expected .qmodel or .umodel)",
                path.display()
            ),
        }
    }
}

/// Policy layer around native path selection for model files.
///
/// OS file dialogs are already provided by GPUI's platform abstraction. This layer does not
/// reimplement them; it owns smodel file policy (allowed extensions and default new name).
pub struct FilesOps;

impl FilesOps {
    pub fn open_model(
        cx: &mut App,
    ) -> impl Future<Output = Result<Option<PathBuf>, FilesError>> + use<> {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open model".into()),
        });

        async move {
            match receiver.await {
                Ok(Ok(Some(mut paths))) => match paths.pop() {
                    Some(path) if is_model_file(&path) => Ok(Some(path)),
                    Some(path) => Err(FilesError::UnsupportedModelFile(path)),
                    None => Ok(None),
                },
                Ok(Ok(None)) => Ok(None),
                Ok(Err(_)) | Err(_) => Err(FilesError::DialogUnavailable),
            }
        }
    }

    pub fn new_model(
        cx: &mut App,
    ) -> impl Future<Output = Result<Option<PathBuf>, FilesError>> + use<> {
        let directory = std::env::current_dir()
            .ok()
            .filter(|dir| !dir.to_string_lossy().starts_with(r"\\"))
            .unwrap_or_else(std::env::temp_dir);
        let receiver = cx.prompt_for_new_path(&directory, Some(DEFAULT_NEW_NAME));

        async move {
            match receiver.await {
                Ok(Ok(Some(path))) => normalize_new_model_path(path).map(Some),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(_)) | Err(_) => Err(FilesError::DialogUnavailable),
            }
        }
    }
}

fn is_model_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("qmodel") || ext.eq_ignore_ascii_case("umodel"))
}

fn normalize_new_model_path(mut path: PathBuf) -> Result<PathBuf, FilesError> {
    match path.extension().and_then(|ext| ext.to_str()) {
        None | Some("") => {
            path.set_extension("qmodel");
            Ok(path)
        }
        Some(ext) if ext.eq_ignore_ascii_case("qmodel") || ext.eq_ignore_ascii_case("umodel") => {
            Ok(path)
        }
        Some(_) => Err(FilesError::UnsupportedModelFile(path)),
    }
}
