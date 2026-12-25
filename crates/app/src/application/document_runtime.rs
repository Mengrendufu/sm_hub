//! Single-document runtime: owns working text, parsed cache, stable NodeId
//! catalog, diagnostics, history, dirty state and inspector field errors.
//! File access is delegated to `ModelFileStore`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use qmodel_core::xml as qxml;
use umodel_core::xml as uxml;

use crate::application::contracts::{
    CodegenLanguage, FieldError, InspectorInfo, NodeId, OutlineKind, OutlineRow, PendingEdit,
    RenderSubjectId,
};
use crate::application::file_monitor::FileStatus;
use crate::application::model_core::{
    DiagnosticSeverity, ModelCore, ModelDiagnostic, ModelFormat, ParsedModel,
};
use crate::application::model_editing::{
    ElementAction, ModelEditKind, ModelEditSpec, ModelEditing, editable_fields, path_for_node,
};
use crate::application::model_file_store::ModelFileStore;
use crate::application::model_layout::ModelLayout;
use crate::application::node_catalog::NodeCatalog;
use crate::application::private_hsms::{
    DocumentLifecycleEvt, DocumentLifecycleHsm, DocumentPhase, SaveEffect, SavePhase,
    SaveTransactionEvt, SaveTransactionHsm,
};

const HISTORY_LIMIT: usize = 128;

#[derive(Clone)]
struct HistoryEntry {
    text: String,
    catalog: NodeCatalog,
}

pub struct DocumentRuntime {
    path: Option<PathBuf>,
    format: Option<ModelFormat>,
    disk_text: String,
    text: String,
    parsed: Option<ParsedModel>,
    catalog: NodeCatalog,
    diagnostics: Vec<ModelDiagnostic>,
    dirty: bool,
    error: Option<String>,
    file_status: FileStatus,
    revision: u64,
    outline: Vec<OutlineRow>,
    undo_history: Vec<HistoryEntry>,
    redo_history: Vec<HistoryEntry>,
    field_error: Option<FieldError>,
    lifecycle: DocumentLifecycleHsm,
    save_transaction: SaveTransactionHsm,
}

impl Default for DocumentRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentRuntime {
    pub fn new() -> Self {
        Self {
            path: None,
            format: None,
            disk_text: String::new(),
            text: String::new(),
            parsed: None,
            catalog: NodeCatalog::new(),
            diagnostics: Vec::new(),
            dirty: false,
            error: None,
            file_status: FileStatus::Untracked,
            revision: 0,
            outline: Vec::new(),
            undo_history: Vec::new(),
            redo_history: Vec::new(),
            field_error: None,
            lifecycle: DocumentLifecycleHsm::new(),
            save_transaction: SaveTransactionHsm::new(),
        }
    }

    fn reset_lifecycle(&mut self) {
        self.lifecycle = DocumentLifecycleHsm::new();
    }

    fn reset_lifecycle_from_document(&mut self) {
        self.lifecycle = DocumentLifecycleHsm::new();
        if self.path.is_some() {
            let _ = self.lifecycle.dispatch(&DocumentLifecycleEvt::OPEN_SIG);
            let _ = self.lifecycle.dispatch(&DocumentLifecycleEvt::LOAD_OK_SIG);
            if self.dirty {
                let _ = self.lifecycle.dispatch(&DocumentLifecycleEvt::EDIT_SIG);
            }
        }
    }

    fn sync_lifecycle_after_text_change(&mut self) {
        let event = if self.dirty {
            DocumentLifecycleEvt::EDIT_SIG
        } else {
            DocumentLifecycleEvt::TEXT_CLEAN_SIG
        };
        let _ = self.lifecycle.dispatch(&event);
    }

    pub fn lifecycle_phase(&self) -> DocumentPhase {
        self.lifecycle.phase()
    }

    pub fn save_transaction_phase(&self) -> SavePhase {
        self.save_transaction.phase()
    }

    pub fn has_document(&self) -> bool {
        self.path.is_some()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn format(&self) -> Option<ModelFormat> {
        self.format
    }

    pub fn codegen_language(&self) -> Option<CodegenLanguage> {
        if self.format() != Some(ModelFormat::QModel) {
            return None;
        }
        let language = match self.parsed.as_ref() {
            Some(ParsedModel::QModel(doc)) => qxml::attr(doc, doc.root, "codegen")
                .and_then(CodegenLanguage::from_label)
                .unwrap_or(CodegenLanguage::Rust),
            _ => CodegenLanguage::Rust,
        };
        Some(language)
    }

    pub fn set_codegen_language(&mut self, language: CodegenLanguage) -> Result<(), String> {
        if self.format() != Some(ModelFormat::QModel) {
            let message =
                "code generation language is only supported for qmodel documents".to_string();
            self.error = Some(message.clone());
            return Err(message);
        }
        let Some(root) = self.root_node_id() else {
            let message = "model root is unavailable".to_string();
            self.error = Some(message.clone());
            return Err(message);
        };
        self.commit_field(root, ModelEditKind::Attribute("codegen"), language.label())
    }

    /// Ensure a persisted qmodel carries an explicit `codegen` stamp. Older
    /// models may omit the attribute and rely on the Rust default; stamping
    /// makes the effective language visible in the authoritative text.
    pub fn ensure_codegen_stamp(&mut self) -> Result<(), String> {
        if self.format() != Some(ModelFormat::QModel) {
            return Ok(());
        }
        let Some(ParsedModel::QModel(doc)) = self.parsed.as_ref() else {
            return Ok(());
        };
        if qxml::attr(doc, doc.root, "codegen").is_some() {
            return Ok(());
        }
        let language = self
            .codegen_language()
            .unwrap_or(CodegenLanguage::Rust);
        self.set_codegen_language(language)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn parsed(&self) -> Option<&ParsedModel> {
        self.parsed.as_ref()
    }

    pub fn catalog(&self) -> &NodeCatalog {
        &self.catalog
    }

    pub fn outline(&self) -> &[OutlineRow] {
        &self.outline
    }

    pub fn diagnostics(&self) -> &[ModelDiagnostic] {
        &self.diagnostics
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn file_status(&self) -> FileStatus {
        self.file_status
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn field_error(&self) -> Option<&FieldError> {
        self.field_error.as_ref()
    }

    pub fn clear_field_error(&mut self) {
        self.field_error = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_history.is_empty()
    }

    pub fn set_error(&mut self, error: String) {
        self.error = Some(error);
    }

    pub fn node_index(&self, id: NodeId) -> Option<usize> {
        let parsed = self.parsed.as_ref()?;
        let index = self.catalog.index_of(id)?;
        (index < parsed_node_count(parsed)).then_some(index)
    }

    pub fn node_tag(&self, id: NodeId) -> Option<&str> {
        let parsed = self.parsed.as_ref()?;
        let index = self.node_index(id)?;
        Some(parsed_node_tag(parsed, index))
    }

    pub fn root_node_id(&self) -> Option<NodeId> {
        let parsed = self.parsed.as_ref()?;
        let root = match parsed {
            ParsedModel::QModel(doc) => doc.root,
            ParsedModel::UModel(doc) => doc.root,
        };
        self.catalog.id_at(root)
    }

    pub fn outline_owner_node(&self, id: NodeId) -> Option<NodeId> {
        let parsed = self.parsed.as_ref()?;
        let format = parsed.format();
        let mut current = Some(self.catalog.index_of(id)?);
        while let Some(index) = current {
            let tag = parsed_node_tag(parsed, index);
            if outline_visible(format, tag) {
                return self.catalog.id_at(index);
            }
            current = parsed_node_parent(parsed, index);
        }
        None
    }

    pub fn statechart_subject(
        &self,
        subject: Option<RenderSubjectId>,
    ) -> Option<(usize, usize)> {
        let parsed = self.parsed.as_ref()?;
        let ParsedModel::QModel(doc) = parsed else {
            return None;
        };
        if let Some(subject) = subject {
            if let Some(index) = self.catalog.index_of(subject.0) {
                if let Some(found) = qmodel_subject_for_node(doc, index) {
                    return Some(found);
                }
            }
        }
        first_statechart_in(doc, doc.root)
    }

    pub fn specific_statechart_subject(
        &self,
        subject: RenderSubjectId,
    ) -> Option<(usize, usize)> {
        let parsed = self.parsed.as_ref()?;
        let ParsedModel::QModel(doc) = parsed else {
            return None;
        };
        let index = self.catalog.index_of(subject.0)?;
        qmodel_subject_for_node(doc, index)
    }

    pub fn file_path_for_subject(&self, subject: RenderSubjectId) -> Option<String> {
        let ParsedModel::QModel(doc) = self.parsed.as_ref()? else {
            return None;
        };
        let index = self.catalog.index_of(subject.0)?;
        let node = doc.nodes.get(index)?;
        if node.tag != "file" {
            return None;
        }
        qxml::attr(doc, index, "path").map(str::to_string)
    }

    pub fn file_template_for_subject(
        &self,
        subject: RenderSubjectId,
    ) -> Option<(String, String)> {
        let path = self.file_path_for_subject(subject)?;
        if path.ends_with('/') {
            return None;
        }
        let ParsedModel::QModel(doc) = self.parsed.as_ref()? else {
            return None;
        };
        let index = self.catalog.index_of(subject.0)?;
        if doc.nodes.get(index)?.tag != "file" {
            return None;
        }
        let text = qxml::block_text(doc, index, "text").unwrap_or_default();
        Some((path, text))
    }

    pub fn render_title_for_subject(&self, subject: RenderSubjectId) -> Option<String> {
        match self.parsed.as_ref()? {
            ParsedModel::QModel(doc) => {
                if let Some(path) = self.file_path_for_subject(subject) {
                    return Some(format!("file — {path}"));
                }
                let class_node = self
                    .specific_statechart_subject(subject)
                    .map(|(class_node, _)| class_node)
                    .or_else(|| {
                        self.catalog
                            .index_of(subject.0)
                            .and_then(|index| enclosing_class(doc, index))
                    })
                    .or_else(|| first_class_in(doc, doc.root));
                class_node
                    .and_then(|class_node| qxml::attr(doc, class_node, "name"))
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
                    .or_else(|| self.file_name())
            }
            ParsedModel::UModel(_) => self.file_name().or_else(|| Some("umodel".into())),
        }
    }

    pub fn file_name(&self) -> Option<String> {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
    }

    pub fn inspector_info(&self, node: NodeId) -> Option<InspectorInfo> {
        let index = self.node_index(node)?;
        let parsed = self.parsed.as_ref()?;
        let mut info = match parsed {
            ParsedModel::QModel(doc) => qmodel_inspector_info(doc, index)?,
            ParsedModel::UModel(doc) => umodel_inspector_info(doc, index)?,
        };
        info.edits = editable_fields(parsed, index);
        Some(info)
    }

    pub fn path_text_for_node(&self, node: NodeId) -> Option<String> {
        let index = self.node_index(node)?;
        match self.parsed.as_ref()? {
            ParsedModel::QModel(doc) if doc.nodes[index].tag == "file" => {
                qxml::attr(doc, index, "path").map(str::to_string)
            }
            _ => None,
        }
    }

    pub fn can_move_node(&self, node: NodeId) -> (bool, bool) {
        let Some(format) = self.format else {
            return (false, false);
        };
        let Some(index) = self.node_index(node) else {
            return (false, false);
        };
        let Some(parsed) = self.parsed.as_ref() else {
            return (false, false);
        };
        let Some(path) = path_for_node(parsed, index) else {
            return (false, false);
        };
        let up = ModelEditing::can_move_sibling(format, &self.text, &path, -1);
        let down = ModelEditing::can_move_sibling(format, &self.text, &path, 1);
        (up, down)
    }

    pub fn folded_layout_keys(&self, folded: &HashSet<NodeId>) -> HashSet<String> {
        let Some(parsed) = self.parsed.as_ref() else {
            return HashSet::new();
        };
        let mut keys = HashSet::new();
        for id in folded {
            let Some(index) = self.catalog.index_of(*id) else {
                continue;
            };
            match parsed {
                ParsedModel::QModel(doc) if index < doc.nodes.len() => {
                    keys.insert(ModelLayout::qmodel_node_key(doc, index));
                }
                ParsedModel::UModel(doc) if index < doc.nodes.len() => {
                    keys.insert(ModelLayout::umodel_node_key(doc, index));
                }
                _ => {}
            }
        }
        keys
    }

    pub fn source_for_index(&self, index: usize) -> String {
        let Some(parsed) = self.parsed.as_ref() else {
            return self.text.clone();
        };
        match parsed {
            ParsedModel::QModel(doc) => doc
                .nodes
                .get(index)
                .map(|node| source_lines(&doc.text, node.line, node.end_line))
                .unwrap_or_default(),
            ParsedModel::UModel(doc) => doc
                .nodes
                .get(index)
                .map(|node| source_lines(&doc.text, node.line, node.end_line))
                .unwrap_or_default(),
        }
    }

    pub fn open(&mut self, path: &Path, store: &mut ModelFileStore) -> Result<(), String> {
        let result = self.open_inner(path, store);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        result
    }

    fn open_inner(&mut self, path: &Path, store: &mut ModelFileStore) -> Result<(), String> {
        let format = format_for_path(path)?;
        let bytes = store.read_model(path)?;
        let text = String::from_utf8(bytes.clone())
            .map_err(|_| format!("{} is not valid UTF-8", path.display()))?;

        if let Some(old_path) = self.path.as_deref() {
            if old_path != path {
                store.forget(old_path);
            }
        }

        self.clear_history();
        self.path = Some(path.to_path_buf());
        self.format = Some(format);
        self.disk_text = text.clone();
        self.text = text;
        self.dirty = false;
        self.file_status = FileStatus::Current;
        store.observe_baseline(path, &bytes);
        self.reparse_and_cache_fresh(format);
        self.field_error = None;
        self.revision = self.revision.wrapping_add(1);
        self.reset_lifecycle_from_document();
        Ok(())
    }

    pub fn new_at(&mut self, path: PathBuf, store: &mut ModelFileStore) -> Result<(), String> {
        let result = self.new_at_inner(path, store);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        result
    }

    fn new_at_inner(&mut self, path: PathBuf, store: &mut ModelFileStore) -> Result<(), String> {
        let format = format_for_path(&path)?;
        let text = match format {
            ModelFormat::QModel => {
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\" codegen=\"Rust\"/>\n"
                    .to_string()
            }
            ModelFormat::UModel => {
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\n<umodel format=\"umodel-1\"/>\n"
                    .to_string()
            }
        };

        if let Some(old_path) = self.path.as_deref() {
            store.forget(old_path);
        }
        self.clear_history();
        self.path = Some(path);
        self.format = Some(format);
        self.disk_text = String::new();
        self.text = text;
        self.dirty = true;
        self.file_status = FileStatus::Untracked;
        if let Some(path) = self.path.as_deref() {
            store.forget(path);
        }
        self.reparse_and_cache_fresh(format);
        self.field_error = None;
        self.revision = self.revision.wrapping_add(1);
        self.reset_lifecycle();
        let _ = self.lifecycle.dispatch(&DocumentLifecycleEvt::NEW_SIG);
        Ok(())
    }

    pub fn set_source_text(&mut self, text: String) -> bool {
        let changed = self.apply_user_text(text);
        if changed {
            self.field_error = None;
        }
        changed
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_history.pop() else {
            return false;
        };
        if entry.text == self.text {
            return false;
        }
        self.redo_history.push(HistoryEntry {
            text: self.text.clone(),
            catalog: self.catalog.clone(),
        });
        if self.redo_history.len() > HISTORY_LIMIT {
            self.redo_history.remove(0);
        }
        self.restore_history_entry(entry);
        self.field_error = None;
        self.sync_lifecycle_after_text_change();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo_history.pop() else {
            return false;
        };
        if entry.text == self.text {
            return false;
        }
        self.undo_history.push(HistoryEntry {
            text: self.text.clone(),
            catalog: self.catalog.clone(),
        });
        if self.undo_history.len() > HISTORY_LIMIT {
            self.undo_history.remove(0);
        }
        self.restore_history_entry(entry);
        self.field_error = None;
        self.sync_lifecycle_after_text_change();
        true
    }

    fn clear_history(&mut self) {
        self.undo_history.clear();
        self.redo_history.clear();
    }

    fn apply_user_text(&mut self, text: String) -> bool {
        if self.text == text {
            return false;
        }
        self.undo_history.push(HistoryEntry {
            text: self.text.clone(),
            catalog: self.catalog.clone(),
        });
        if self.undo_history.len() > HISTORY_LIMIT {
            self.undo_history.remove(0);
        }
        self.redo_history.clear();
        let changed = self.set_text_inner(text);
        if changed {
            self.sync_lifecycle_after_text_change();
        }
        changed
    }

    fn set_text_inner(&mut self, text: String) -> bool {
        if self.text == text {
            return false;
        }
        self.text = text;
        self.dirty = self.text != self.disk_text;
        if let Some(format) = self.format {
            self.diagnostics = ModelCore::validate(format, &self.text);
            match ModelCore::parse(format, &self.text) {
                Ok(parsed) => {
                    let catalog =
                        NodeCatalog::reconcile(self.parsed.as_ref(), Some(&self.catalog), &parsed);
                    self.catalog = catalog;
                    self.parsed = Some(parsed);
                    self.rebuild_outline();
                }
                Err(_) => {
                    // Keep the last valid parsed tree visible while the user
                    // fixes a temporary syntax error in the source editor.
                }
            }
            self.error = first_error(&self.diagnostics);
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn restore_history_entry(&mut self, entry: HistoryEntry) -> bool {
        if entry.text == self.text {
            return false;
        }
        self.text = entry.text;
        self.dirty = self.text != self.disk_text;
        if let Some(format) = self.format {
            self.diagnostics = ModelCore::validate(format, &self.text);
            match ModelCore::parse(format, &self.text) {
                Ok(parsed) => {
                    let catalog = if entry.catalog.matches_parsed(&parsed) {
                        entry.catalog
                    } else {
                        NodeCatalog::reconcile(self.parsed.as_ref(), Some(&self.catalog), &parsed)
                    };
                    self.catalog = catalog;
                    self.parsed = Some(parsed);
                    self.rebuild_outline();
                }
                Err(_) => {}
            }
            self.error = first_error(&self.diagnostics);
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn reparse_and_cache_fresh(&mut self, format: ModelFormat) {
        self.diagnostics = ModelCore::validate(format, &self.text);
        match ModelCore::parse(format, &self.text) {
            Ok(parsed) => {
                let catalog = NodeCatalog::fresh(&parsed, Some(&self.catalog));
                self.catalog = catalog;
                self.parsed = Some(parsed);
                self.rebuild_outline();
            }
            Err(_) => {
                self.parsed = None;
                let catalog = NodeCatalog::empty_preserving_seed(&self.catalog);
                self.catalog = catalog;
                self.outline.clear();
            }
        }
        self.error = first_error(&self.diagnostics);
    }

    fn rebuild_outline(&mut self) {
        let outline = match self.parsed.as_ref() {
            Some(ParsedModel::QModel(doc)) => qmodel_outline(doc, &self.catalog),
            Some(ParsedModel::UModel(doc)) => umodel_outline(doc, &self.catalog),
            None => Vec::new(),
        };
        self.outline = outline;
    }

    fn resolve_node_path(&self, node: NodeId) -> Result<(ModelFormat, Vec<usize>), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let index = self
            .catalog
            .index_of(node)
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let path = path_for_node(parsed, index)
            .ok_or_else(|| "selected element path is unavailable".to_string())?;
        Ok((format, path))
    }

    pub fn commit_field(
        &mut self,
        node: NodeId,
        target: ModelEditKind,
        value: &str,
    ) -> Result<(), String> {
        let result: Result<(), String> = (|| {
            let (format, path) = self.resolve_node_path(node)?;
            let spec = ModelEditSpec {
                path,
                target,
                value: value.to_string(),
            };
            let text = ModelEditing::apply(format, &self.text, &spec)
                .map_err(|error| format!("model edit failed: {error}"))?;
            self.apply_user_text(text);
            Ok(())
        })();
        match &result {
            Ok(()) => {
                self.field_error = None;
            }
            Err(message) => {
                self.error = Some(message.clone());
                self.field_error = Some(FieldError {
                    target,
                    message: message.clone(),
                });
            }
        }
        result
    }

    pub fn apply_element_action(
        &mut self,
        node: NodeId,
        action: ElementAction,
    ) -> Result<(), String> {
        let result: Result<(), String> = (|| {
            let (format, path) = self.resolve_node_path(node)?;
            let text = ModelEditing::apply_action(format, &self.text, &path, action)
                .map_err(|error| format!("model action failed: {error}"))?;
            self.apply_user_text(text);
            Ok(())
        })();
        if let Err(message) = &result {
            self.error = Some(message.clone());
        } else {
            self.field_error = None;
        }
        result
    }

    pub fn add_choice_branch(
        &mut self,
        node: NodeId,
        else_branch: bool,
    ) -> Result<(), String> {
        let result: Result<(), String> = (|| {
            let (format, path) = self.resolve_node_path(node)?;
            let guard = if else_branch { None } else { Some("") };
            let text = ModelEditing::add_branch(format, &self.text, &path, guard)
                .map_err(|error| format!("model branch edit failed: {error}"))?;
            self.apply_user_text(text);
            Ok(())
        })();
        if let Err(message) = &result {
            self.error = Some(message.clone());
        } else {
            self.field_error = None;
        }
        result
    }

    pub fn move_node(&mut self, node: NodeId, delta: i32) -> Result<(), String> {
        let result: Result<(), String> = (|| {
            let (format, path) = self.resolve_node_path(node)?;
            let text = ModelEditing::move_sibling(format, &self.text, &path, delta)
                .map_err(|error| format!("model move failed: {error}"))?;
            self.apply_user_text(text);
            Ok(())
        })();
        if let Err(message) = &result {
            self.error = Some(message.clone());
        } else {
            self.field_error = None;
        }
        result
    }

    pub fn rename_path(&mut self, node: NodeId, new_path: &str) -> Result<(), String> {
        let result: Result<(), String> = (|| {
            let (format, path) = self.resolve_node_path(node)?;
            let text = ModelEditing::rename_file_path(format, &self.text, &path, new_path)
                .map_err(|error| format!("file rename failed: {error}"))?;
            self.apply_user_text(text);
            Ok(())
        })();
        if let Err(message) = &result {
            self.error = Some(message.clone());
        } else {
            self.field_error = None;
        }
        result
    }

    pub fn reparent_file(&mut self, source: NodeId, target: NodeId) -> Result<(), String> {
        let result: Result<(), String> = (|| {
            let format = self.format.ok_or_else(|| "no model open".to_string())?;
            if format != ModelFormat::QModel {
                return Err("file hierarchy move is only supported for qmodel".to_string());
            }
            let parsed = self
                .parsed
                .as_ref()
                .ok_or_else(|| "model is not currently parsed".to_string())?;
            let source_index = self
                .catalog
                .index_of(source)
                .ok_or_else(|| "dragged element is no longer available".to_string())?;
            let target_index = self
                .catalog
                .index_of(target)
                .ok_or_else(|| "drop target is no longer available".to_string())?;
            let ParsedModel::QModel(doc) = parsed else {
                return Err("file hierarchy move is only supported for qmodel".to_string());
            };
            let source_path = path_for_node(parsed, source_index)
                .ok_or_else(|| "dragged element path is unavailable".to_string())?;
            let target_dir = if doc.nodes[target_index].tag == "model" {
                String::new()
            } else if doc.nodes[target_index].tag == "file"
                && qxml::attr(doc, target_index, "path").is_some_and(|path| path.ends_with('/'))
            {
                qxml::attr(doc, target_index, "path")
                    .unwrap_or_default()
                    .to_string()
            } else {
                return Err("drop target must be the model root or a directory".to_string());
            };
            let text = ModelEditing::reparent_file_path(
                format,
                &self.text,
                &source_path,
                &target_dir,
            )
            .map_err(|error| format!("file hierarchy move failed: {error}"))?;
            self.apply_user_text(text);
            Ok(())
        })();
        if let Err(message) = &result {
            self.error = Some(message.clone());
        } else {
            self.field_error = None;
        }
        result
    }

    pub fn commit_pending(&mut self, pending: &[PendingEdit]) -> Result<(), String> {
        self.apply_pending(pending)
    }

    pub fn save(
        &mut self,
        pending: &[PendingEdit],
        store: &mut ModelFileStore,
    ) -> Result<(), String> {
        self.commit_pending(pending)?;
        self.save_inner(store)
    }

    pub fn save_as(
        &mut self,
        path: &Path,
        pending: &[PendingEdit],
        store: &mut ModelFileStore,
    ) -> Result<(), String> {
        self.save_as_inner(path, pending, store)
    }

    fn apply_pending(&mut self, pending: &[PendingEdit]) -> Result<(), String> {
        self.field_error = None;
        for edit in pending {
            let result: Result<(), String> = (|| {
                let (format, path) = self.resolve_node_path(edit.node)?;
                let spec = ModelEditSpec {
                    path,
                    target: edit.target,
                    value: edit.value.clone(),
                };
                let text = ModelEditing::apply(format, &self.text, &spec)
                    .map_err(|error| format!("model edit failed: {error}"))?;
                self.apply_user_text(text);
                Ok(())
            })();
            if let Err(message) = result {
                self.error = Some(message.clone());
                self.field_error = Some(FieldError {
                    target: edit.target,
                    message: message.clone(),
                });
                return Err(message);
            }
        }
        self.field_error = None;
        Ok(())
    }

    fn save_error(&mut self, message: String) -> Result<(), String> {
        self.error = Some(message.clone());
        Err(message)
    }

    fn check_baseline_for_save(
        &mut self,
        path: &Path,
        store: &mut ModelFileStore,
    ) -> Result<(), String> {
        match store.check_baseline_detailed(path) {
            Ok(FileStatus::Changed) => {
                self.file_status = FileStatus::Changed;
                let _ = self
                    .save_transaction
                    .dispatch(&SaveTransactionEvt::CONFLICT_SIG);
                let reloaded = if self.path.as_deref() == Some(path) {
                    self.reload_external_discard(path, store)
                } else {
                    false
                };
                let message = if reloaded {
                    "external change detected; external content loaded and local edits discarded"
                        .to_string()
                } else {
                    "external change detected; external reload failed, local edits preserved and not written"
                        .to_string()
                };
                return self.save_error(message);
            }
            Ok(FileStatus::Missing) => {
                self.file_status = FileStatus::Missing;
                let _ = self
                    .save_transaction
                    .dispatch(&SaveTransactionEvt::CONFLICT_SIG);
                return self.save_error("file missing; not overwriting".to_string());
            }
            Ok(status) => {
                self.file_status = status;
            }
            Err(error) => {
                self.file_status = FileStatus::Unreadable;
                let _ = self
                    .save_transaction
                    .dispatch(&SaveTransactionEvt::CONFLICT_SIG);
                return self.save_error(format!("cannot check file before save: {error}"));
            }
        }
        let effects = self
            .save_transaction
            .dispatch(&SaveTransactionEvt::BASELINE_OK_SIG);
        if !effects.contains(&SaveEffect::WriteFile) {
            return self.save_error("save transaction did not request a file write".to_string());
        }
        Ok(())
    }

    fn write_save_file(&mut self, path: &Path, store: &ModelFileStore) -> Result<(), String> {
        if let Err(error) = store.write_atomic(path, self.text.as_bytes()) {
            let _ = self
                .save_transaction
                .dispatch(&SaveTransactionEvt::WRITE_FAILED_SIG);
            return self.save_error(format!("save failed: {error}"));
        }
        let effects = self
            .save_transaction
            .dispatch(&SaveTransactionEvt::WRITE_OK_SIG);
        if !effects.contains(&SaveEffect::CommitBaseline) {
            return self.save_error("save transaction did not request a baseline commit".to_string());
        }
        Ok(())
    }

    fn finish_save_transaction(&mut self, store: &mut ModelFileStore, path: &Path) {
        store.observe_baseline(path, self.text.as_bytes());
        self.disk_text = self.text.clone();
        self.dirty = false;
        self.file_status = FileStatus::Current;
        self.error = first_error(&self.diagnostics);
        self.field_error = None;
        let _ = self
            .save_transaction
            .dispatch(&SaveTransactionEvt::COMMIT_OK_SIG);
        let _ = self
            .lifecycle
            .dispatch(&DocumentLifecycleEvt::SAVE_SUCCEEDED_SIG);
    }

    fn save_inner(&mut self, store: &mut ModelFileStore) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return self.save_error("no document to save".to_string());
        };
        if self.format.is_none() {
            return self.save_error("document has no model format".to_string());
        }
        if self.save_transaction.phase() != SavePhase::Idle {
            return self.save_error("save transaction already in progress".to_string());
        }
        self.ensure_codegen_stamp()?;

        let effects = self
            .save_transaction
            .dispatch(&SaveTransactionEvt::START_SIG);
        if !effects.contains(&SaveEffect::CheckBaseline) {
            return self.save_error("save transaction did not request a baseline check".to_string());
        }
        self.check_baseline_for_save(&path, store)?;
        self.write_save_file(&path, store)?;
        self.finish_save_transaction(store, &path);
        Ok(())
    }

    fn save_as_inner(
        &mut self,
        path: &Path,
        pending: &[PendingEdit],
        store: &mut ModelFileStore,
    ) -> Result<(), String> {
        let Some(current_path) = self.path.clone() else {
            return self.save_error("no open document to save as".to_string());
        };
        let Some(format) = self.format else {
            return self.save_error("document has no model format".to_string());
        };
        self.commit_pending(pending)?;

        let target_format = match format_for_path(path) {
            Ok(target_format) => target_format,
            Err(error) => return self.save_error(error),
        };
        if target_format != format {
            let expected_extension = match format {
                ModelFormat::QModel => "qmodel",
                ModelFormat::UModel => "umodel",
            };
            return self.save_error(format!(
                "save as target {} does not match open model format (.{expected_extension})",
                path.display()
            ));
        }
        if path == current_path.as_path() {
            return self.save_inner(store);
        }
        if self.save_transaction.phase() != SavePhase::Idle {
            return self.save_error("save transaction already in progress".to_string());
        }
        self.ensure_codegen_stamp()?;

        let effects = self
            .save_transaction
            .dispatch(&SaveTransactionEvt::START_SIG);
        if !effects.contains(&SaveEffect::CheckBaseline) {
            return self.save_error("save transaction did not request a baseline check".to_string());
        }
        // A different target path is normally untracked, but still apply the
        // same baseline check contract before committing the write.
        self.check_baseline_for_save(path, store)?;
        self.write_save_file(path, store)?;
        store.forget(&current_path);
        self.path = Some(path.to_path_buf());
        self.finish_save_transaction(store, path);
        Ok(())
    }

    pub fn poll_external(&mut self, store: &mut ModelFileStore) -> bool {
        let Some(path) = self.path.clone() else {
            return false;
        };
        let status = store.check_baseline(&path);
        let status_changed = self.file_status != status;

        if status == FileStatus::Changed {
            self.file_status = status;
            let reloaded = self.reload_external_discard(&path, store);
            return reloaded || status_changed;
        }

        self.file_status = status;
        if self.lifecycle.phase() == DocumentPhase::Conflict
            && status == FileStatus::Current
        {
            let _ = self
                .lifecycle
                .dispatch(&DocumentLifecycleEvt::EXTERNAL_CURRENT_SIG);
        }
        status_changed
    }

    /// External disk content wins over local edits: always reload the
    /// authoritative file, discarding local temporary edits and history.
    fn reload_external_discard(&mut self, path: &Path, store: &mut ModelFileStore) -> bool {
        if matches!(
            self.lifecycle.phase(),
            DocumentPhase::Clean | DocumentPhase::Dirty
        ) {
            let _ = self
                .lifecycle
                .dispatch(&DocumentLifecycleEvt::EXTERNAL_CHANGED_SIG);
        }
        if self.lifecycle.phase() == DocumentPhase::Conflict {
            let _ = self
                .lifecycle
                .dispatch(&DocumentLifecycleEvt::RELOAD_DISCARD_SIG);
        }
        let reloaded = self.reload_from_disk(path, store);
        if self.lifecycle.phase() == DocumentPhase::Reloading {
            let event = if reloaded {
                DocumentLifecycleEvt::RELOAD_OK_SIG
            } else {
                DocumentLifecycleEvt::RELOAD_FAILED_SIG
            };
            let _ = self.lifecycle.dispatch(&event);
        }
        reloaded
    }

    fn reload_from_disk(&mut self, path: &Path, store: &mut ModelFileStore) -> bool {
        let Some(format) = self.format else {
            return false;
        };
        let Ok(bytes) = store.read_model(path) else {
            self.file_status = FileStatus::Unreadable;
            return false;
        };
        let Ok(text) = String::from_utf8(bytes.clone()) else {
            self.file_status = FileStatus::Unreadable;
            return false;
        };
        store.observe_baseline(path, &bytes);
        self.clear_history();
        self.disk_text = text.clone();
        self.text = text;
        self.dirty = false;
        self.file_status = FileStatus::Current;
        self.diagnostics = ModelCore::validate(format, &self.text);
        match ModelCore::parse(format, &self.text) {
            Ok(parsed) => {
                let catalog =
                    NodeCatalog::reconcile(self.parsed.as_ref(), Some(&self.catalog), &parsed);
                self.catalog = catalog;
                self.parsed = Some(parsed);
                self.rebuild_outline();
            }
            Err(_) => {
                self.parsed = None;
                let catalog = NodeCatalog::empty_preserving_seed(&self.catalog);
                self.catalog = catalog;
                self.outline.clear();
            }
        }
        self.error = first_error(&self.diagnostics);
        self.field_error = None;
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

pub(crate) fn format_for_path(path: &Path) -> Result<ModelFormat, String> {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("qmodel") => Ok(ModelFormat::QModel),
        Some(ext) if ext.eq_ignore_ascii_case("umodel") => Ok(ModelFormat::UModel),
        _ => Err(format!(
            "unsupported model file: {} (expected .qmodel or .umodel)",
            path.display()
        )),
    }
}

fn first_error(diagnostics: &[ModelDiagnostic]) -> Option<String> {
    diagnostics
        .iter()
        .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .map(|diagnostic| format!("line {}: {}", diagnostic.line, diagnostic.message))
}

fn source_lines(text: &str, start_line: usize, end_line: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return String::new();
    }
    let start = start_line
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));
    let end = end_line
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1))
        .max(start);
    lines[start..=end].join("\n")
}

fn parsed_node_count(parsed: &ParsedModel) -> usize {
    match parsed {
        ParsedModel::QModel(doc) => doc.nodes.len(),
        ParsedModel::UModel(doc) => doc.nodes.len(),
    }
}

fn parsed_node_tag<'a>(parsed: &'a ParsedModel, index: usize) -> &'a str {
    match parsed {
        ParsedModel::QModel(doc) => &doc.nodes[index].tag,
        ParsedModel::UModel(doc) => &doc.nodes[index].tag,
    }
}

fn parsed_node_parent(parsed: &ParsedModel, index: usize) -> Option<usize> {
    match parsed {
        ParsedModel::QModel(doc) => doc.nodes[index].parent,
        ParsedModel::UModel(doc) => doc.nodes[index].parent,
    }
}

fn outline_visible(format: ModelFormat, tag: &str) -> bool {
    match format {
        ModelFormat::QModel => matches!(
            tag,
            "model" | "package" | "class" | "statechart" | "attribute" | "operation" | "file"
        ),
        ModelFormat::UModel => matches!(
            tag,
            "package" | "subsystem" | "component" | "interface" | "attribute" | "operation"
        ),
    }
}

fn first_class_in(doc: &qxml::Doc, idx: usize) -> Option<usize> {
    if doc.nodes[idx].tag == "class" {
        return Some(idx);
    }
    for &child in &doc.nodes[idx].children {
        if let Some(found) = first_class_in(doc, child) {
            return Some(found);
        }
    }
    None
}

fn enclosing_class(doc: &qxml::Doc, idx: usize) -> Option<usize> {
    let mut current = Some(idx);
    while let Some(i) = current {
        if doc.nodes[i].tag == "class" {
            return Some(i);
        }
        current = doc.nodes[i].parent;
    }
    None
}

fn first_statechart_in(doc: &qxml::Doc, idx: usize) -> Option<(usize, usize)> {
    if doc.nodes[idx].tag == "class" {
        if let Some(statechart_node) = qxml::kids(doc, idx, "statechart").into_iter().next() {
            return Some((idx, statechart_node));
        }
    }
    for &child in &doc.nodes[idx].children {
        if let Some(found) = first_statechart_in(doc, child) {
            return Some(found);
        }
    }
    None
}

fn qmodel_subject_for_node(doc: &qxml::Doc, idx: usize) -> Option<(usize, usize)> {
    let mut current = Some(idx);
    while let Some(i) = current {
        match doc.nodes[i].tag.as_str() {
            "statechart" => {
                let class_node = doc.nodes[i]
                    .parent
                    .filter(|&parent| doc.nodes[parent].tag == "class")
                    .or_else(|| first_class_in(doc, i))?;
                return Some((class_node, i));
            }
            "class" => {
                if let Some(statechart_node) =
                    qxml::kids(doc, i, "statechart").into_iter().next()
                {
                    return Some((i, statechart_node));
                }
            }
            _ => {}
        }
        current = doc.nodes[i].parent;
    }
    first_statechart_in(doc, idx)
}

#[derive(Clone)]
struct OutlineDraft {
    id: NodeId,
    kind: OutlineKind,
    label: String,
    meta: String,
    children: Vec<OutlineDraft>,
    has_statechart: bool,
    file_path: Option<String>,
}

impl OutlineDraft {
    fn into_row(self) -> OutlineRow {
        OutlineRow {
            id: self.id,
            kind: self.kind,
            label: self.label,
            meta: self.meta,
            children: self.children.into_iter().map(OutlineDraft::into_row).collect(),
            has_statechart: self.has_statechart,
        }
    }
}

enum QFileEntry {
    Other(OutlineDraft),
    Dir(String),
    File(usize),
}

fn parent_q_dir(path: &str, dir_paths: &[String]) -> Option<String> {
    dir_paths
        .iter()
        .filter(|dir| path.len() > dir.len() && path.starts_with(dir.as_str()))
        .max_by_key(|dir| dir.len())
        .cloned()
}

fn build_q_dir(
    path: String,
    dirs: &mut HashMap<String, OutlineDraft>,
    files: &[OutlineDraft],
    children: &mut HashMap<Option<String>, Vec<QFileEntry>>,
) -> Option<OutlineDraft> {
    let mut node = dirs.remove(&path)?;
    let mut out = Vec::new();
    if let Some(items) = children.remove(&Some(path)) {
        for item in items {
            match item {
                QFileEntry::Other(other) => out.push(other),
                QFileEntry::Dir(next) => {
                    if let Some(child) = build_q_dir(next, dirs, files, children) {
                        out.push(child);
                    }
                }
                QFileEntry::File(ix) => {
                    if let Some(file) = files.get(ix) {
                        out.push(file.clone());
                    }
                }
            }
        }
    }
    node.children = out;
    Some(node)
}

fn nest_qmodel_file_children(root: &mut OutlineDraft) {
    let mut dirs: HashMap<String, OutlineDraft> = HashMap::new();
    let mut files: Vec<OutlineDraft> = Vec::new();
    let mut entries: Vec<QFileEntry> = Vec::new();
    for child in std::mem::take(&mut root.children) {
        if let Some(path) = child.file_path.clone() {
            if path.ends_with('/') {
                dirs.insert(path.clone(), child);
                entries.push(QFileEntry::Dir(path));
            } else {
                let ix = files.len();
                files.push(child);
                entries.push(QFileEntry::File(ix));
            }
        } else {
            entries.push(QFileEntry::Other(child));
        }
    }
    let dir_paths: Vec<String> = dirs.keys().cloned().collect();
    let mut child_items: HashMap<Option<String>, Vec<QFileEntry>> = HashMap::new();
    let mut root_entries: Vec<QFileEntry> = Vec::new();
    for entry in entries {
        match &entry {
            QFileEntry::Other(_) => root_entries.push(entry),
            QFileEntry::Dir(path) => {
                if let Some(parent) = parent_q_dir(path, &dir_paths) {
                    child_items.entry(Some(parent)).or_default().push(entry);
                } else {
                    root_entries.push(entry);
                }
            }
            QFileEntry::File(ix) => {
                let child_path = files
                    .get(*ix)
                    .and_then(|file| file.file_path.as_deref())
                    .unwrap_or("");
                if let Some(parent) = parent_q_dir(child_path, &dir_paths) {
                    child_items.entry(Some(parent)).or_default().push(entry);
                } else {
                    root_entries.push(entry);
                }
            }
        }
    }
    let mut nested = Vec::new();
    for entry in root_entries {
        match entry {
            QFileEntry::Other(node) => nested.push(node),
            QFileEntry::Dir(path) => {
                if let Some(node) = build_q_dir(path, &mut dirs, &files, &mut child_items) {
                    nested.push(node);
                }
            }
            QFileEntry::File(ix) => {
                if let Some(node) = files.get(ix) {
                    nested.push(node.clone());
                }
            }
        }
    }
    root.children = nested;
}

fn qmodel_outline(doc: &qxml::Doc, catalog: &NodeCatalog) -> Vec<OutlineRow> {
    fn enclosing_statechart(doc: &qxml::Doc, idx: usize) -> Option<(usize, usize)> {
        let mut current = Some(idx);
        while let Some(i) = current {
            match doc.nodes[i].tag.as_str() {
                "statechart" => {
                    return doc.nodes[i]
                        .parent
                        .filter(|&parent| doc.nodes[parent].tag == "class")
                        .map(|parent| (parent, i));
                }
                "class" => {
                    return qxml::kids(doc, i, "statechart")
                        .into_iter()
                        .next()
                        .map(|sc| (i, sc));
                }
                _ => current = doc.nodes[i].parent,
            }
        }
        None
    }

    fn walk(doc: &qxml::Doc, catalog: &NodeCatalog, idx: usize) -> Option<OutlineDraft> {
        let node = &doc.nodes[idx];
        let tag = node.tag.as_str();
        let name = qxml::attr(doc, idx, "name").unwrap_or("");
        let path = qxml::attr(doc, idx, "path").unwrap_or("");
        let is_dir = tag == "file" && path.ends_with('/');
        let label = if tag == "statechart" {
            "SM".to_string()
        } else if tag == "model" {
            "model".to_string()
        } else if is_dir {
            path.to_string()
        } else if tag == "file" {
            path.rsplit('/').next().unwrap_or(path).to_string()
        } else if name.is_empty() {
            tag.to_string()
        } else {
            name.to_string()
        };
        let meta = if tag == "statechart" {
            qxml::attr(doc, idx, "evt")
                .filter(|evt| !evt.is_empty())
                .unwrap_or("statechart")
                .to_string()
        } else if tag == "model" {
            "qmodel".to_string()
        } else if is_dir {
            "directory".to_string()
        } else if tag == "file" {
            "file".to_string()
        } else if matches!(tag, "attribute" | "operation") {
            qxml::attr(doc, idx, "type")
                .filter(|ty| !ty.is_empty())
                .unwrap_or(tag)
                .to_string()
        } else {
            tag.to_string()
        };
        let children = node
            .children
            .iter()
            .copied()
            .filter(|&child| {
                matches!(
                    doc.nodes[child].tag.as_str(),
                    "package" | "class" | "statechart" | "attribute" | "operation" | "file"
                )
            })
            .filter_map(|child| walk(doc, catalog, child))
            .collect();
        let kind = match tag {
            "model" => OutlineKind::Model,
            "package" => OutlineKind::Package,
            "file" if is_dir => OutlineKind::Directory,
            "file" => OutlineKind::File,
            "class" => OutlineKind::Class,
            "statechart" => OutlineKind::Statechart,
            "attribute" => OutlineKind::Attribute,
            "operation" => OutlineKind::Operation,
            _ => OutlineKind::Unknown,
        };
        let has_statechart = tag == "class" && !qxml::kids(doc, idx, "statechart").is_empty();
        let _ = enclosing_statechart(doc, idx);
        Some(OutlineDraft {
            id: catalog.id_at(idx)?,
            kind,
            label,
            meta,
            children,
            has_statechart,
            file_path: (tag == "file").then(|| path.to_string()),
        })
    }

    let root = doc.root;
    let Some(mut draft) = walk(doc, catalog, root) else {
        return Vec::new();
    };
    nest_qmodel_file_children(&mut draft);
    vec![draft.into_row()]
}

fn umodel_outline(doc: &uxml::Doc, catalog: &NodeCatalog) -> Vec<OutlineRow> {
    fn walk(doc: &uxml::Doc, catalog: &NodeCatalog, idx: usize) -> Option<OutlineDraft> {
        let node = &doc.nodes[idx];
        let tag = node.tag.as_str();
        let name = uxml::attr(doc, idx, "name").unwrap_or("");
        let label = if name.is_empty() {
            tag.to_string()
        } else {
            name.to_string()
        };
        let meta = if tag == "interface" {
            format!(
                "interface · {}",
                uxml::attr(doc, idx, "role").unwrap_or("provides")
            )
        } else if matches!(tag, "attribute" | "operation") {
            uxml::attr(doc, idx, "type")
                .filter(|ty| !ty.is_empty())
                .unwrap_or(tag)
                .to_string()
        } else {
            tag.to_string()
        };
        let children = if matches!(tag, "attribute" | "operation") {
            Vec::new()
        } else {
            node.children
                .iter()
                .copied()
                .filter(|&child| {
                    matches!(
                        doc.nodes[child].tag.as_str(),
                        "package"
                            | "subsystem"
                            | "component"
                            | "interface"
                            | "attribute"
                            | "operation"
                    )
                })
                .filter_map(|child| walk(doc, catalog, child))
                .collect()
        };
        let kind = match tag {
            "package" => OutlineKind::Package,
            "subsystem" => OutlineKind::Subsystem,
            "component" => OutlineKind::Component,
            "interface" => OutlineKind::Interface,
            "attribute" => OutlineKind::Attribute,
            "operation" => OutlineKind::Operation,
            _ => OutlineKind::Unknown,
        };
        Some(OutlineDraft {
            id: catalog.id_at(idx)?,
            kind,
            label,
            meta,
            children,
            has_statechart: false,
            file_path: None,
        })
    }

    let root = doc.root;
    doc.nodes[root]
        .children
        .iter()
        .copied()
        .filter(|&child| {
            matches!(
                doc.nodes[child].tag.as_str(),
                "package"
                    | "subsystem"
                    | "component"
                    | "interface"
                    | "attribute"
                    | "operation"
            )
        })
        .filter_map(|child| walk(doc, catalog, child))
        .map(OutlineDraft::into_row)
        .collect()
}

fn push_inspector_field(fields: &mut Vec<(String, String)>, label: &str, value: &str) {
    let value = value.trim_end();
    if !value.trim().is_empty() {
        fields.push((label.to_string(), value.to_string()));
    }
}

fn qmodel_inspector_info(doc: &qxml::Doc, node: usize) -> Option<InspectorInfo> {
    let n = doc.nodes.get(node)?;
    let tag = n.tag.as_str();
    let name = qxml::attr(doc, node, "name").unwrap_or("").to_string();
    let mut fields = Vec::new();
    let title = match tag {
        "package" => {
            push_inspector_field(&mut fields, "Kind", "package");
            push_inspector_field(&mut fields, "Name", &name);
            format!("package {name}")
        }
        "model" => {
            push_inspector_field(&mut fields, "Kind", "model");
            if let Some(framework) = qxml::attr(doc, node, "framework") {
                push_inspector_field(&mut fields, "Framework", framework);
            }
            if let Some(codegen) = qxml::attr(doc, node, "codegen") {
                push_inspector_field(&mut fields, "Codegen", codegen);
            }
            "model".to_string()
        }
        "file" => {
            push_inspector_field(&mut fields, "Kind", "file");
            if let Some(path) = qxml::attr(doc, node, "path") {
                push_inspector_field(&mut fields, "Path", path);
                format!("file {path}")
            } else {
                "file".to_string()
            }
        }
        "class" => {
            push_inspector_field(&mut fields, "Kind", "class");
            push_inspector_field(&mut fields, "Name", &name);
            if let Some(super_name) = qxml::attr(doc, node, "super") {
                push_inspector_field(&mut fields, "Super", super_name);
            }
            format!("class {name}")
        }
        "statechart" => {
            push_inspector_field(&mut fields, "Kind", "statechart");
            if let Some(evt) = qxml::attr(doc, node, "evt") {
                push_inspector_field(&mut fields, "Event type", evt);
            }
            let states = qxml::kids(doc, node, "state");
            push_inspector_field(&mut fields, "States", &states.len().to_string());
            if let Some(initial) = qxml::kids(doc, node, "initial").into_iter().next() {
                if let Some(target) = qxml::attr(doc, initial, "target") {
                    push_inspector_field(&mut fields, "Initial target", target);
                }
            }
            "SM (statechart)".to_string()
        }
        "attribute" => {
            push_inspector_field(&mut fields, "Kind", "attribute");
            push_inspector_field(&mut fields, "Name", &name);
            if let Some(ty) = qxml::attr(doc, node, "type") {
                push_inspector_field(&mut fields, "Type", ty);
            }
            if let Some(visibility) = qxml::attr(doc, node, "visibility") {
                push_inspector_field(&mut fields, "Visibility", visibility);
            }
            if let Some(modifiers) = qxml::attr(doc, node, "modifiers") {
                push_inspector_field(&mut fields, "Modifiers", modifiers);
            }
            format!("attribute {name}")
        }
        "operation" => {
            push_inspector_field(&mut fields, "Kind", "operation");
            push_inspector_field(&mut fields, "Name", &name);
            if let Some(ty) = qxml::attr(doc, node, "type") {
                push_inspector_field(&mut fields, "Return type", ty);
            }
            if let Some(visibility) = qxml::attr(doc, node, "visibility") {
                push_inspector_field(&mut fields, "Visibility", visibility);
            }
            if let Some(modifiers) = qxml::attr(doc, node, "modifiers") {
                push_inspector_field(&mut fields, "Modifiers", modifiers);
            }
            if let Some(code) = qxml::block_text(doc, node, "code") {
                push_inspector_field(&mut fields, "Code", &code);
            }
            format!("operation {name}")
        }
        "state" => {
            push_inspector_field(&mut fields, "Kind", "state");
            push_inspector_field(&mut fields, "Name", &name);
            if let Some(super_name) = qxml::attr(doc, node, "super") {
                push_inspector_field(&mut fields, "Super", super_name);
            }
            if let Some(entry) = qxml::block_text(doc, node, "entry") {
                push_inspector_field(&mut fields, "Entry", &entry);
            }
            if let Some(exit) = qxml::block_text(doc, node, "exit") {
                push_inspector_field(&mut fields, "Exit", &exit);
            }
            format!("state {name}")
        }
        "initial" => {
            push_inspector_field(&mut fields, "Kind", "initial");
            if let Some(target) = qxml::attr(doc, node, "target") {
                push_inspector_field(&mut fields, "Target", target);
            }
            if let Some(action) = qxml::block_text(doc, node, "action") {
                push_inspector_field(&mut fields, "Action", &action);
            }
            "initial".to_string()
        }
        "history" => {
            push_inspector_field(&mut fields, "Kind", "history");
            if let Some(kind) = qxml::attr(doc, node, "type") {
                push_inspector_field(&mut fields, "History type", kind);
            }
            if let Some(target) = qxml::attr(doc, node, "target") {
                push_inspector_field(&mut fields, "Target", target);
            }
            if let Some(action) = qxml::block_text(doc, node, "action") {
                push_inspector_field(&mut fields, "Action", &action);
            }
            "history".to_string()
        }
        "tran" => {
            push_inspector_field(&mut fields, "Kind", "tran");
            if let Some(trig) = qxml::attr(doc, node, "trig") {
                push_inspector_field(&mut fields, "Trigger", trig);
            }
            if let Some(target) = qxml::attr(doc, node, "target") {
                push_inspector_field(&mut fields, "Target", target);
            }
            if let Some(via) = qxml::attr(doc, node, "via") {
                push_inspector_field(&mut fields, "Via", via);
            }
            if let Some(guard) = qxml::block_text(doc, node, "guard") {
                push_inspector_field(&mut fields, "Guard", &guard);
            }
            if let Some(action) = qxml::block_text(doc, node, "action") {
                push_inspector_field(&mut fields, "Action", &action);
            }
            let title = qxml::attr(doc, node, "trig")
                .filter(|trig| !trig.is_empty())
                .map(|trig| format!("tran {trig}"))
                .unwrap_or_else(|| "tran".to_string());
            title
        }
        "choice" => {
            push_inspector_field(&mut fields, "Kind", "choice");
            if let Some(target) = qxml::attr(doc, node, "target") {
                push_inspector_field(&mut fields, "Target", target);
            }
            if let Some(via) = qxml::attr(doc, node, "via") {
                push_inspector_field(&mut fields, "Via", via);
            }
            if let Some(guard) = qxml::block_text(doc, node, "guard") {
                push_inspector_field(&mut fields, "Guard", &guard);
            }
            if let Some(action) = qxml::block_text(doc, node, "action") {
                push_inspector_field(&mut fields, "Action", &action);
            }
            "choice".to_string()
        }
        "else" => {
            push_inspector_field(&mut fields, "Kind", "else");
            if let Some(target) = qxml::attr(doc, node, "target") {
                push_inspector_field(&mut fields, "Target", target);
            }
            if let Some(via) = qxml::attr(doc, node, "via") {
                push_inspector_field(&mut fields, "Via", via);
            }
            if let Some(action) = qxml::block_text(doc, node, "action") {
                push_inspector_field(&mut fields, "Action", &action);
            }
            "else".to_string()
        }
        other => {
            push_inspector_field(&mut fields, "Kind", other);
            push_inspector_field(&mut fields, "Name", &name);
            if name.is_empty() {
                other.to_string()
            } else {
                format!("{other} {name}")
            }
        }
    };
    if let Some(doc_text) = qxml::block_text(doc, node, "doc") {
        push_inspector_field(&mut fields, "Doc", &doc_text);
    }
    push_inspector_field(&mut fields, "Line", &n.line.to_string());
    Some(InspectorInfo {
        title,
        fields,
        edits: Vec::new(),
    })
}

fn umodel_inspector_info(doc: &uxml::Doc, node: usize) -> Option<InspectorInfo> {
    let n = doc.nodes.get(node)?;
    let tag = n.tag.as_str();
    let name = uxml::attr(doc, node, "name").unwrap_or("").to_string();
    let mut fields = Vec::new();
    push_inspector_field(&mut fields, "Kind", tag);
    push_inspector_field(&mut fields, "Name", &name);
    if tag == "interface" {
        push_inspector_field(
            &mut fields,
            "Role",
            uxml::attr(doc, node, "role").unwrap_or("provides"),
        );
    }
    if matches!(tag, "attribute" | "operation") {
        if let Some(ty) = uxml::attr(doc, node, "type") {
            push_inspector_field(&mut fields, "Type", ty);
        }
    }
    if matches!(tag, "dependency" | "realize") {
        if let Some(label) = uxml::attr(doc, node, "label") {
            push_inspector_field(&mut fields, "Label", label);
        }
    }
    if let Some(note) = uxml::block_text(doc, node, "note") {
        push_inspector_field(&mut fields, "Note", &note);
    }
    push_inspector_field(&mut fields, "Line", &n.line.to_string());
    let title = if name.is_empty() {
        tag.to_string()
    } else {
        format!("{tag} {name}")
    };
    Some(InspectorInfo {
        title,
        fields,
        edits: Vec::new(),
    })
}
