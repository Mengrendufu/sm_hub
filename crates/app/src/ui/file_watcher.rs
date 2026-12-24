//! Platform file-event source for the frontend.
//!
//! Watches the target model's parent directory non-recursively so atomic
//! replacement (rename over the target) keeps producing events. The callback
//! only emits a coalesced wake hint; it never reads file bytes, owns content
//! baselines, writes files, or decides reload/conflict policy.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};

/// Low-frequency shell fallback for missed events (WSL2 mounts, network file
/// systems, or watcher registration failures).
pub const FALLBACK_POLL_INTERVAL: Duration = Duration::from_secs(5);
/// Debounce applied by the shell after a wake hint arrives.
pub const EVENT_DEBOUNCE: Duration = Duration::from_millis(60);

pub struct FileWatcher {
    watcher: Option<RecommendedWatcher>,
    watched_dir: Option<PathBuf>,
    target: Arc<Mutex<Option<PathBuf>>>,
    _sender: Sender<()>,
    receiver: Receiver<()>,
}

impl Default for FileWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FileWatcher {
    pub fn new() -> Self {
        let (sender, receiver) = async_channel::bounded(1);
        let target = Arc::new(Mutex::new(None));
        let callback_target = Arc::clone(&target);
        let callback_sender = sender.clone();
        let watcher = RecommendedWatcher::new(
            move |result: notify::Result<notify::Event>| {
                handle_notify_result(result, &callback_target, &callback_sender);
            },
            Config::default().with_event_kinds(EventKindMask::CORE),
        )
        .ok();
        Self {
            watcher,
            watched_dir: None,
            target,
            _sender: sender,
            receiver,
        }
    }

    /// Returns a clone of the coalesced wake receiver (bounded capacity 1).
    pub fn events(&self) -> Receiver<()> {
        self.receiver.clone()
    }

    /// Points the watcher at the target's parent directory, or clears it.
    ///
    /// Switching paths unwatches the old directory before installing the new
    /// watch. Missing targets/parents and watch failures are ignored; the
    /// shell fallback timer remains responsible for eventual detection.
    pub fn set_path(&mut self, path: Option<&Path>) {
        let next_target = path.and_then(normalize_target);
        {
            let current = self.lock_target();
            if *current == next_target {
                return;
            }
        }

        if let (Some(watcher), Some(old_dir)) = (self.watcher.as_mut(), self.watched_dir.take()) {
            let _ = watcher.unwatch(&old_dir);
        }

        {
            let mut current = self.lock_target();
            *current = next_target.clone();
        }

        let Some(target) = next_target else {
            return;
        };
        let Some(parent) = parent_dir(&target) else {
            return;
        };
        if !parent.is_dir() {
            return;
        }
        if let Some(watcher) = self.watcher.as_mut() {
            if watcher.watch(&parent, RecursiveMode::NonRecursive).is_ok() {
                self.watched_dir = Some(parent);
            }
        }
    }

    fn lock_target(&self) -> std::sync::MutexGuard<'_, Option<PathBuf>> {
        self.target
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn normalize_target(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        return None;
    }
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else if let Ok(cwd) = std::env::current_dir() {
        Some(cwd.join(path))
    } else {
        Some(path.to_path_buf())
    }
}

fn parent_dir(target: &Path) -> Option<PathBuf> {
    let parent = target.parent()?;
    if parent.as_os_str().is_empty() {
        return std::env::current_dir().ok();
    }
    if parent.is_absolute() {
        Some(parent.to_path_buf())
    } else {
        std::env::current_dir().ok().map(|cwd| cwd.join(parent))
    }
}

/// Matches only the target filename; unrelated sibling events are ignored.
fn matches_target(event_path: &Path, target: &Path) -> bool {
    match (event_path.file_name(), target.file_name()) {
        (Some(event_name), Some(target_name)) => event_name == target_name,
        _ => false,
    }
}

fn handle_notify_result(
    result: notify::Result<notify::Event>,
    target: &Mutex<Option<PathBuf>>,
    sender: &Sender<()>,
) {
    let wake = match result {
        Ok(event) => {
            let guard = target
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match guard.as_deref() {
                Some(target) => event
                    .paths
                    .iter()
                    .any(|path| matches_target(path, target)),
                None => false,
            }
        }
        // Let the shell perform a full check when the native backend reports
        // an error, so missed events degrade to fallback polling.
        Err(_) => true,
    };
    if wake {
        // Capacity 1 coalesces bursts; a full channel already has a wake.
        let _ = sender.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use async_channel::TryRecvError;

    use super::*;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_watch_dir() -> PathBuf {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sm_hub_file_watcher_{}_{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait_for_wake(events: &Receiver<()>, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match events.try_recv() {
                Ok(()) => return true,
                Err(TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(TryRecvError::Closed) => return false,
            }
        }
    }

    #[test]
    fn matches_only_target_filename() {
        let target = Path::new("/models/demo.qmodel");
        assert!(matches_target(Path::new("/models/demo.qmodel"), target));
        assert!(matches_target(Path::new("demo.qmodel"), target));
        assert!(!matches_target(Path::new("/models/other.qmodel"), target));
        assert!(!matches_target(
            Path::new("/models/demo.qmodel.tmp"),
            target
        ));
        assert!(!matches_target(Path::new("/models"), target));
    }

    #[test]
    fn wakes_on_target_change_and_ignores_unrelated_file() {
        let dir = temp_watch_dir();
        let target = dir.join("model.qmodel");
        let unrelated = dir.join("other.qmodel");
        fs::write(&target, b"v1").unwrap();
        fs::write(&unrelated, b"u1").unwrap();

        let mut watcher = FileWatcher::new();
        assert!(watcher.watcher.is_some(), "native watcher unavailable");
        watcher.set_path(Some(&target));
        assert!(watcher.watched_dir.is_some(), "parent directory watch failed");
        let events = watcher.events();

        fs::write(&unrelated, b"u2").unwrap();
        std::thread::sleep(Duration::from_millis(150));
        assert!(
            matches!(events.try_recv(), Err(TryRecvError::Empty)),
            "unrelated file produced a wake hint"
        );

        fs::write(&target, b"v2").unwrap();
        assert!(
            wait_for_wake(&events, Duration::from_secs(5)),
            "target change produced no wake hint"
        );

        watcher.set_path(None);
        assert!(watcher.watched_dir.is_none());

        drop(watcher);
        let _ = fs::remove_dir_all(&dir);
    }
}
