use std::fmt;
use std::path::{Path, PathBuf};

use gpui_kit::*;

use crate::application::model_core::ModelFormat;

const DEFAULT_NEW_NAME: &str = "new_model.qmodel";

#[derive(Debug)]
pub enum FilesError {
    DialogUnavailable,
    UnsupportedModelFile(PathBuf),
    ModelFormatMismatch { path: PathBuf, format: ModelFormat },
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
            Self::ModelFormatMismatch { path, format } => write!(
                f,
                "save target {} must match active model format (.{})",
                path.display(),
                format.label()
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
        let directory = dialog_directory(None);
        let receiver = cx.prompt_for_new_path(&directory, Some(DEFAULT_NEW_NAME));

        async move {
            match receiver.await {
                Ok(Ok(Some(path))) => normalize_new_model_path(path).map(Some),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(_)) | Err(_) => Err(FilesError::DialogUnavailable),
            }
        }
    }

    pub fn save_model_as(
        cx: &mut App,
        directory: Option<PathBuf>,
        suggested_name: String,
        format: ModelFormat,
    ) -> impl Future<Output = Result<Option<PathBuf>, FilesError>> + use<> {
        let directory = dialog_directory(directory);
        let suggested_name = if suggested_name.trim().is_empty() {
            format!("new_model.{}", format.label())
        } else {
            suggested_name
        };
        let receiver = cx.prompt_for_new_path(&directory, Some(suggested_name.as_str()));

        async move {
            match receiver.await {
                Ok(Ok(Some(path))) => normalize_save_model_path(path, format).map(Some),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(_)) | Err(_) => Err(FilesError::DialogUnavailable),
            }
        }
    }
}

fn dialog_directory(preferred: Option<PathBuf>) -> PathBuf {
    preferred
        .filter(|dir| dir.is_dir() && !is_unc_path(dir))
        .or_else(|| std::env::current_dir().ok().filter(|dir| !is_unc_path(dir)))
        .unwrap_or_else(std::env::temp_dir)
}

fn is_unc_path(path: &Path) -> bool {
    path.to_string_lossy().starts_with(r"\\")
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

fn normalize_save_model_path(
    mut path: PathBuf,
    format: ModelFormat,
) -> Result<PathBuf, FilesError> {
    let expected = format.label();
    match path.extension().and_then(|ext| ext.to_str()) {
        None | Some("") => {
            path.set_extension(expected);
            Ok(path)
        }
        Some(ext) if ext.eq_ignore_ascii_case(expected) => Ok(path),
        Some(_) => Err(FilesError::ModelFormatMismatch { path, format }),
    }
}

#[cfg(test)]
mod tests {
    use super::{FilesError, normalize_save_model_path};
    use crate::application::model_core::ModelFormat;
    use std::path::PathBuf;

    #[test]
    fn save_as_path_is_normalized_to_active_model_format() {
        assert_eq!(
            normalize_save_model_path(PathBuf::from("model"), ModelFormat::QModel).unwrap(),
            PathBuf::from("model.qmodel")
        );
        assert_eq!(
            normalize_save_model_path(PathBuf::from("model"), ModelFormat::UModel).unwrap(),
            PathBuf::from("model.umodel")
        );
        assert_eq!(
            normalize_save_model_path(PathBuf::from("model.UMODEL"), ModelFormat::UModel).unwrap(),
            PathBuf::from("model.UMODEL")
        );
        assert!(matches!(
            normalize_save_model_path(PathBuf::from("model.umodel"), ModelFormat::QModel),
            Err(FilesError::ModelFormatMismatch { .. })
        ));
    }
}
