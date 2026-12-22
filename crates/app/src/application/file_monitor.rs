use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Disk-content fingerprint kept only for equality checks inside this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fingerprint {
    len: u64,
    hash: u64,
}

impl Fingerprint {
    fn of(bytes: &[u8]) -> Self {
        // FNV-1a 64: no external dependency, deterministic, and detects
        // same-length in-place edits that metadata-only checks miss.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self {
            len: bytes.len() as u64,
            hash,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Untracked,
    Current,
    Changed,
    Missing,
    Unreadable,
}

impl FileStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Untracked => "Untracked",
            Self::Current => "Current",
            Self::Changed => "Changed",
            Self::Missing => "Missing",
            Self::Unreadable => "Unreadable",
        }
    }
}

#[derive(Debug)]
pub struct FileMonitorError {
    pub path: PathBuf,
    pub source: io::Error,
}

impl fmt::Display for FileMonitorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "failed to check monitored file {}: {}",
            self.path.display(),
            self.source
        )
    }
}

impl std::error::Error for FileMonitorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Tracks the last acknowledged disk content for open files and reports
/// external changes. It never owns document text, writes files, or decides
/// conflict resolution.
#[derive(Default)]
pub struct FileMonitor {
    baselines: BTreeMap<PathBuf, Fingerprint>,
}

impl FileMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the last known disk content after a successful load or save.
    pub fn observe(&mut self, path: impl Into<PathBuf>, bytes: &[u8]) {
        self.baselines.insert(path.into(), Fingerprint::of(bytes));
    }

    /// Compare the current disk content against the last acknowledged baseline.
    pub fn check(&self, path: &Path) -> Result<FileStatus, FileMonitorError> {
        let Some(baseline) = self.baselines.get(path) else {
            return Ok(FileStatus::Untracked);
        };

        match std::fs::read(path) {
            Ok(bytes) if Fingerprint::of(&bytes) == *baseline => Ok(FileStatus::Current),
            Ok(_) => Ok(FileStatus::Changed),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(FileStatus::Missing),
            Err(source) => Err(FileMonitorError {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub fn forget(&mut self, path: &Path) {
        self.baselines.remove(path);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{FileMonitor, FileStatus};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_model_path() -> PathBuf {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sm_hub_file_monitor_{}_{id}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("model.qmodel")
    }

    #[test]
    fn reports_current_changed_missing_and_untracked() {
        let path = temp_model_path();
        let parent = path.parent().unwrap().to_path_buf();
        fs::write(&path, b"model-v1").unwrap();

        let mut monitor = FileMonitor::new();
        assert_eq!(monitor.check(&path).unwrap(), FileStatus::Untracked);

        monitor.observe(&path, b"model-v1");
        assert_eq!(monitor.check(&path).unwrap(), FileStatus::Current);

        // Same length, different content: catches in-place external edits
        // that only compare size or timestamps.
        fs::write(&path, b"model-v2").unwrap();
        assert_eq!(monitor.check(&path).unwrap(), FileStatus::Changed);

        monitor.observe(&path, b"model-v2");
        assert_eq!(monitor.check(&path).unwrap(), FileStatus::Current);

        fs::remove_file(&path).unwrap();
        assert_eq!(monitor.check(&path).unwrap(), FileStatus::Missing);

        monitor.forget(&path);
        assert_eq!(monitor.check(&path).unwrap(), FileStatus::Untracked);

        fs::remove_dir_all(parent).unwrap();
    }
}
