//! Model-bound user preferences.
//!
//! v0 has no parser/writer yet, so language memory lives in an in-memory map
//! keyed by the model path. Once the real `.qmodel` reader/writer lands, the
//! same accessors can persist the value in the model (or a sidecar) without
//! touching callers.

use std::collections::HashMap;

pub const DEFAULT_LANGUAGE: &str = "Rust";

/// Stable key for a model file: canonical path when it exists on disk,
/// otherwise the displayed path string.
pub fn model_key(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.to_string())
}

#[derive(Default)]
pub struct ModelMemory {
    languages: HashMap<String, String>,
}

impl ModelMemory {
    pub fn language_for(&self, key: &str) -> String {
        self.languages
            .get(key)
            .cloned()
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_string())
    }

    pub fn remember_language(&mut self, key: &str, lang: &str) {
        self.languages.insert(key.to_string(), lang.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_rust() {
        let memory = ModelMemory::default();
        assert_eq!(memory.language_for("models/a.qmodel"), "Rust");
    }

    #[test]
    fn remembers_language_per_model() {
        let mut memory = ModelMemory::default();
        memory.remember_language("models/a.qmodel", "C");
        memory.remember_language("models/b.qmodel", "TypeScript");
        assert_eq!(memory.language_for("models/a.qmodel"), "C");
        assert_eq!(memory.language_for("models/b.qmodel"), "TypeScript");
        assert_eq!(memory.language_for("models/c.qmodel"), "Rust");
    }
}
