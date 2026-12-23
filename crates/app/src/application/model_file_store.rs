//! Sole owner of model-file disk reads, atomic writes, and content baselines.
//!
//! Every other backend module treats model files through this interface.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::application::file_monitor::{FileMonitor, FileMonitorError, FileStatus};

static NEXT_TEMP_WRITE: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub struct ModelFileStore {
    monitor: FileMonitor,
}

impl ModelFileStore {
    pub fn new() -> Self {
        Self {
            monitor: FileMonitor::new(),
        }
    }

    /// Read the committed bytes of a model file.
    pub fn read_model(&self, path: &Path) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
    }

    /// Write the target atomically: write a sibling temporary file, then
    /// replace the target. The previous target stays untouched on failure.
    pub fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("model");
        let nonce = NEXT_TEMP_WRITE.fetch_add(1, Ordering::Relaxed);
        let temp_name = format!(".{file_name}.tmp.{}.{}", std::process::id(), nonce);
        let temp_path = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(temp_name),
            _ => std::path::PathBuf::from(temp_name),
        };

        if let Err(error) = std::fs::write(&temp_path, bytes) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(error.to_string());
        }
        match std::fs::rename(&temp_path, path) {
            Ok(()) => Ok(()),
            Err(error) => {
                let _ = std::fs::remove_file(&temp_path);
                Err(error.to_string())
            }
        }
    }

    /// Report the current disk status relative to the acknowledged baseline.
    pub fn check_baseline(&self, path: &Path) -> FileStatus {
        match self.monitor.check(path) {
            Ok(status) => status,
            Err(_) => FileStatus::Unreadable,
        }
    }

    /// Detailed variant used where the save path needs the monitor error text.
    pub fn check_baseline_detailed(
        &self,
        path: &Path,
    ) -> Result<FileStatus, FileMonitorError> {
        self.monitor.check(path)
    }

    pub fn observe_baseline(&mut self, path: &Path, bytes: &[u8]) {
        self.monitor.observe(path, bytes);
    }

    pub fn forget(&mut self, path: &Path) {
        self.monitor.forget(path);
    }
}
