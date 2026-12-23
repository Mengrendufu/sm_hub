use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use gpui_kit::*;
use qmodel_core::xml as qxml;
use umodel_core::xml as uxml;

use crate::application::file_monitor::{FileMonitor, FileStatus};
use crate::application::model_core::{
    DiagnosticSeverity, ModelCore, ModelDiagnostic, ModelFormat, ParsedModel,
};
use crate::application::model_editing::{
    ElementAction, InspectorEdit, ModelEditKind, ModelEditSpec, ModelEditing,
};
use crate::application::model_layout::ModelLayout;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineKind {
    Model,
    Package,
    Directory,
    File,
    Subsystem,
    Component,
    Interface,
    Class,
    Statechart,
    Attribute,
    Operation,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineNode {
    pub key: String,
    pub kind: OutlineKind,
    pub label: String,
    pub meta: String,
    pub children: Vec<OutlineNode>,
    pub has_statechart: bool,
}

#[derive(Clone, Debug)]
pub enum RenderSnapshot {
    Statechart {
        doc: qxml::Doc,
        selected_key: String,
        class_node: usize,
        statechart_node: usize,
        fallback: String,
    },
    UModelLayout {
        doc: uxml::Doc,
        selected_key: String,
        fallback: String,
    },
    Text {
        text: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectorInfo {
    pub title: String,
    pub fields: Vec<(String, String)>,
    pub edits: Vec<InspectorEdit>,
}

#[derive(Clone, Debug)]
struct RenderTarget {
    node: usize,
    class_node: Option<usize>,
    statechart_node: Option<usize>,
    layout_key: String,
}

#[derive(Clone, Debug, Default)]
struct NodeKeys {
    outline_key: Option<String>,
    render_key: Option<String>,
}

/// Key translation recorded for a field edit that preserved the node tree
/// (canonical rewriting may change name/path-derived keys inside one node).
#[derive(Clone, Debug)]
pub struct SelectionRemap {
    revision: u64,
    old: NodeKeys,
    new: NodeKeys,
}

impl SelectionRemap {
    pub fn remap_key(&self, key: Option<&str>) -> Option<String> {
        let Some(key) = key else {
            return None;
        };
        if self.old.outline_key.as_deref() == Some(key) {
            return self.new.outline_key.clone();
        }
        if self.old.render_key.as_deref() == Some(key) {
            return self.new.render_key.clone();
        }
        Some(key.to_string())
    }
}

/// Single active model document. Owns the working text, parsed model cache,
/// dirty state, and file monitoring baseline.
pub struct DocumentSession {
    path: Option<PathBuf>,
    format: Option<ModelFormat>,
    disk_text: String,
    text: String,
    parsed: Option<ParsedModel>,
    diagnostics: Vec<ModelDiagnostic>,
    dirty: bool,
    error: Option<String>,
    monitor: FileMonitor,
    file_status: FileStatus,
    revision: u64,
    outline: Vec<OutlineNode>,
    rendered: BTreeMap<String, String>,
    render_targets: BTreeMap<String, RenderTarget>,
    undo_history: Vec<String>,
    redo_history: Vec<String>,
    selection_remap: Option<SelectionRemap>,
}

impl DocumentSession {
    pub fn new() -> Self {
        Self {
            path: None,
            format: None,
            disk_text: String::new(),
            text: String::new(),
            parsed: None,
            diagnostics: Vec::new(),
            dirty: false,
            error: None,
            monitor: FileMonitor::new(),
            file_status: FileStatus::Untracked,
            revision: 0,
            outline: Vec::new(),
            rendered: BTreeMap::new(),
            render_targets: BTreeMap::new(),
            undo_history: Vec::new(),
            redo_history: Vec::new(),
            selection_remap: None,
        }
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

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn file_status(&self) -> FileStatus {
        self.file_status
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn diagnostics(&self) -> &[ModelDiagnostic] {
        &self.diagnostics
    }

    pub fn outline(&self) -> Vec<OutlineNode> {
        self.outline.clone()
    }

    #[allow(dead_code)]
    pub fn render_node(&self, key: &str) -> Option<String> {
        self.rendered.get(key).cloned()
    }

    pub fn selection_remap(&self) -> Option<&SelectionRemap> {
        self.selection_remap
            .as_ref()
            .filter(|remap| remap.revision == self.revision)
    }

    pub fn selection_info(&self, key: &str) -> Option<InspectorInfo> {
        let node = self.selection_node(key)?;
        let parsed = self.parsed.as_ref()?;
        let mut info = match parsed {
            ParsedModel::QModel(doc) => qmodel_inspector_info(doc, node)?,
            ParsedModel::UModel(doc) => umodel_inspector_info(doc, node)?,
        };
        info.edits = crate::application::model_editing::editable_fields(parsed, node);
        Some(info)
    }

    fn selection_node(&self, key: &str) -> Option<usize> {
        self.render_targets
            .get(key)
            .map(|target| target.node)
            .or_else(|| node_for_render_key(self.parsed.as_ref()?, key))
    }

    pub fn apply_selection_edit(
        &mut self,
        key: &str,
        target: ModelEditKind,
        value: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = self.apply_selection_edit_inner(key, target, &value);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn apply_selection_edit_inner(
        &mut self,
        key: &str,
        target: ModelEditKind,
        value: &str,
    ) -> Result<(), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        let node = self
            .selection_node(key)
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "model is not currently parsed".to_string())?;
        let path = crate::application::model_editing::path_for_node(parsed, node)
            .ok_or_else(|| "selected element path is unavailable".to_string())?;
        let old_keys = self.selection_keys_for_node(node);
        let spec = ModelEditSpec {
            path: path.clone(),
            target,
            value: value.to_string(),
        };
        let text = ModelEditing::apply(format, &self.text, &spec)
            .map_err(|error| format!("model edit failed: {error}"))?;
        if self.apply_user_text(text) {
            let new_node = self
                .parsed
                .as_ref()
                .and_then(|parsed| node_at_path(parsed, &path));
            if let Some(new_node) = new_node {
                let new_keys = self.selection_keys_for_node(new_node);
                self.selection_remap = Some(SelectionRemap {
                    revision: self.revision,
                    old: old_keys,
                    new: new_keys,
                });
            }
        }
        Ok(())
    }

    fn selection_keys_for_node(&self, node: usize) -> NodeKeys {
        let Some(parsed) = self.parsed.as_ref() else {
            return NodeKeys::default();
        };
        let (outline_key, render_key) = match parsed {
            ParsedModel::QModel(doc) => (
                outline_key_for_node(&self.render_targets, node, |n| {
                    doc.nodes.get(n).and_then(|node| node.parent)
                }),
                self.render_targets
                    .values()
                    .find(|target| target.node == node)
                    .map(|target| target.layout_key.clone())
                    .or_else(|| {
                        (node < doc.nodes.len())
                            .then(|| ModelLayout::qmodel_node_key(doc, node))
                    }),
            ),
            ParsedModel::UModel(doc) => (
                outline_key_for_node(&self.render_targets, node, |n| {
                    doc.nodes.get(n).and_then(|node| node.parent)
                }),
                (node < doc.nodes.len())
                    .then(|| ModelLayout::umodel_node_key(doc, node)),
            ),
        };
        NodeKeys {
            outline_key,
            render_key,
        }
    }

    pub fn add_branch(
        &mut self,
        key: &str,
        guard: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = self.add_branch_inner(key, guard);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn add_branch_inner(&mut self, key: &str, guard: Option<&str>) -> Result<(), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        let node = self
            .selection_node(key)
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "model is not currently parsed".to_string())?;
        let path = crate::application::model_editing::path_for_node(parsed, node)
            .ok_or_else(|| "selected element path is unavailable".to_string())?;
        let text = ModelEditing::add_branch(format, &self.text, &path, guard)
            .map_err(|error| format!("model branch edit failed: {error}"))?;
        self.apply_user_text(text);
        Ok(())
    }

    pub fn apply_element_action(
        &mut self,
        key: &str,
        action: ElementAction,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = self.apply_element_action_inner(key, action);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn apply_element_action_inner(
        &mut self,
        key: &str,
        action: ElementAction,
    ) -> Result<(), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        let node = self
            .selection_node(key)
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "model is not currently parsed".to_string())?;
        let path = crate::application::model_editing::path_for_node(parsed, node)
            .ok_or_else(|| "selected element path is unavailable".to_string())?;
        let text = ModelEditing::apply_action(format, &self.text, &path, action)
            .map_err(|error| format!("model action failed: {error}"))?;
        self.apply_user_text(text);
        Ok(())
    }

    pub fn move_selection(
        &mut self,
        key: &str,
        delta: i32,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = self.move_selection_inner(key, delta);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn move_selection_inner(&mut self, key: &str, delta: i32) -> Result<(), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        let node = self
            .selection_node(key)
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "model is not currently parsed".to_string())?;
        let path = crate::application::model_editing::path_for_node(parsed, node)
            .ok_or_else(|| "selected element path is unavailable".to_string())?;
        let text = ModelEditing::move_sibling(format, &self.text, &path, delta)
            .map_err(|error| format!("model move failed: {error}"))?;
        self.apply_user_text(text);
        Ok(())
    }

    pub fn can_move_selection(&self, key: &str) -> (bool, bool) {
        let Some(format) = self.format else {
            return (false, false);
        };
        let Some(node) = self.selection_node(key) else {
            return (false, false);
        };
        let Some(parsed) = self.parsed.as_ref() else {
            return (false, false);
        };
        let Some(path) = crate::application::model_editing::path_for_node(parsed, node) else {
            return (false, false);
        };
        let up = ModelEditing::can_move_sibling(format, &self.text, &path, -1);
        let down = ModelEditing::can_move_sibling(format, &self.text, &path, 1);
        (up, down)
    }

    pub fn path_text_for_key(&self, key: &str) -> Option<String> {
        let node = self.selection_node(key)?;
        match self.parsed.as_ref()? {
            ParsedModel::QModel(doc) if doc.nodes[node].tag == "file" => {
                qxml::attr(doc, node, "path").map(str::to_string)
            }
            _ => None,
        }
    }

    pub fn rename_file_path(
        &mut self,
        key: &str,
        new_path: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = self.rename_file_path_inner(key, new_path);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn rename_file_path_inner(&mut self, key: &str, new_path: &str) -> Result<(), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        let node = self
            .selection_node(key)
            .ok_or_else(|| "selected element is no longer available".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "model is not currently parsed".to_string())?;
        let path = crate::application::model_editing::path_for_node(parsed, node)
            .ok_or_else(|| "selected element path is unavailable".to_string())?;
        let text = ModelEditing::rename_file_path(format, &self.text, &path, new_path)
            .map_err(|error| format!("file rename failed: {error}"))?;
        self.apply_user_text(text);
        Ok(())
    }

    pub fn reparent_file_path(
        &mut self,
        source_key: &str,
        target_key: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let result = self.reparent_file_path_inner(source_key, target_key);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn reparent_file_path_inner(
        &mut self,
        source_key: &str,
        target_key: &str,
    ) -> Result<(), String> {
        let format = self.format.ok_or_else(|| "no model open".to_string())?;
        if format != ModelFormat::QModel {
            return Err("file hierarchy move is only supported for qmodel".to_string());
        }
        let source_node = self
            .selection_node(source_key)
            .ok_or_else(|| "dragged element is no longer available".to_string())?;
        let target_node = self
            .selection_node(target_key)
            .ok_or_else(|| "drop target is no longer available".to_string())?;
        let parsed = self
            .parsed
            .as_ref()
            .ok_or_else(|| "model is not currently parsed".to_string())?;
        let ParsedModel::QModel(doc) = parsed else {
            return Err("file hierarchy move is only supported for qmodel".to_string());
        };
        let source_path = crate::application::model_editing::path_for_node(parsed, source_node)
            .ok_or_else(|| "dragged element path is unavailable".to_string())?;
        let target_dir = if doc.nodes[target_node].tag == "model" {
            String::new()
        } else if doc.nodes[target_node].tag == "file"
            && qxml::attr(doc, target_node, "path").is_some_and(|path| path.ends_with('/'))
        {
            qxml::attr(doc, target_node, "path")
                .unwrap_or_default()
                .to_string()
        } else {
            return Err("drop target must be the model root or a directory".to_string());
        };
        let text = ModelEditing::reparent_file_path(format, &self.text, &source_path, &target_dir)
            .map_err(|error| format!("file hierarchy move failed: {error}"))?;
        self.apply_user_text(text);
        Ok(())
    }

    /// Map a render-layout row key to the nearest Outline node key (the
    /// owning statechart for a state/transition, or the direct node for
    /// UML elements).  This lets render selection drive the Outline without
    /// retargeting the render window.
    pub fn outline_key_for_render_key(&self, key: &str) -> Option<String> {
        let parsed = self.parsed.as_ref()?;
        match parsed {
            ParsedModel::QModel(doc) => {
                let node = qmodel_node_for_key(doc, key)?;
                outline_key_for_node(&self.render_targets, node, |n| {
                    doc.nodes.get(n).and_then(|node| node.parent)
                })
            }
            ParsedModel::UModel(doc) => {
                let node = umodel_core::find_node_by_key(doc, key)?;
                outline_key_for_node(&self.render_targets, node, |n| {
                    doc.nodes.get(n).and_then(|node| node.parent)
                })
            }
        }
    }

    fn qmodel_render_subject(
        &self,
        doc: &qxml::Doc,
        key: &str,
    ) -> Option<(usize, usize, String)> {
        if let Some(target) = self.render_targets.get(key) {
            let (class_node, statechart_node) = match (target.class_node, target.statechart_node) {
                (Some(class_node), Some(statechart_node)) => (class_node, statechart_node),
                _ => first_statechart_in(doc, doc.root)?,
            };
            let selected_key = if target.statechart_node.is_some() {
                target.layout_key.clone()
            } else {
                ModelLayout::qmodel_node_key(doc, statechart_node)
            };
            return Some((class_node, statechart_node, selected_key));
        }
        let node = qmodel_node_for_key(doc, key)?;
        let mut statechart = None;
        let mut cur = Some(node);
        while let Some(idx) = cur {
            if doc.nodes[idx].tag == "statechart" {
                statechart = Some(idx);
                break;
            }
            cur = doc.nodes[idx].parent;
        }
        let (class_node, statechart_node) = if let Some(statechart_node) = statechart {
            let class_node = doc.nodes[statechart_node]
                .parent
                .filter(|&parent| doc.nodes[parent].tag == "class")
                .or_else(|| first_class_in(doc, statechart_node))?;
            (class_node, statechart_node)
        } else {
            first_statechart_in(doc, node).or_else(|| first_statechart_in(doc, doc.root))?
        };
        Some((
            class_node,
            statechart_node,
            ModelLayout::qmodel_node_key(doc, statechart_node),
        ))
    }

    pub fn render_snapshot(&self, key: &str) -> Option<RenderSnapshot> {
        let fallback = self.rendered.get(key).cloned().unwrap_or_default();
        match self.parsed.as_ref() {
            Some(ParsedModel::QModel(doc)) => {
                let subject = self
                    .qmodel_render_subject(doc, key)
                    .or_else(|| first_statechart_in(doc, doc.root).map(|(class_node, statechart_node)| {
                        (
                            class_node,
                            statechart_node,
                            ModelLayout::qmodel_node_key(doc, statechart_node),
                        )
                    }));
                match subject {
                    Some((class_node, statechart_node, selected_key)) => {
                        Some(RenderSnapshot::Statechart {
                            doc: doc.clone(),
                            selected_key,
                            class_node,
                            statechart_node,
                            fallback,
                        })
                    }
                    None => Some(RenderSnapshot::Text { text: fallback }),
                }
            }
            Some(ParsedModel::UModel(doc)) => Some(RenderSnapshot::UModelLayout {
                doc: doc.clone(),
                selected_key: self
                    .render_targets
                    .get(key)
                    .map(|target| target.layout_key.clone())
                    .unwrap_or_else(|| key.to_string()),
                fallback,
            }),
            None => Some(RenderSnapshot::Text { text: fallback }),
        }
    }

    /// A valid umodel represents the whole project model, so opening it opens
    /// the render window immediately. The first outline node gives the render
    /// window a stable target; an empty umodel uses the document-level key.
    pub fn initial_render_key(&self) -> Option<String> {
        match self.parsed.as_ref()? {
            ParsedModel::UModel(_) => Some(
                self.outline
                    .first()
                    .map(|node| node.key.clone())
                    .unwrap_or_else(|| "umodel".to_string()),
            ),
            ParsedModel::QModel(_) => None,
        }
    }

    /// Render window title is fixed by its rendered subject: the owning class
    /// for qmodel HSM views, or the model file name for umodel views. It does
    /// not vary with the selected sub-node inside that subject.
    pub fn render_title(&self, key: &str) -> Option<String> {
        match self.parsed.as_ref() {
            Some(ParsedModel::QModel(doc)) => {
                let class_node = self
                    .qmodel_render_subject(doc, key)
                    .map(|(class_node, _, _)| class_node)
                    .or_else(|| {
                        self.render_targets.get(key).and_then(|target| {
                            target.class_node.or_else(|| {
                                enclosing_class(doc, target.node)
                                    .or_else(|| first_class_in(doc, target.node))
                            })
                        })
                    })
                    .or_else(|| first_class_in(doc, doc.root));
                class_node
                    .and_then(|class_node| qxml::attr(doc, class_node, "name"))
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
                    .or_else(|| self.file_name())
            }
            Some(ParsedModel::UModel(_)) => self.file_name().or_else(|| Some("umodel".into())),
            None => None,
        }
    }

    fn file_name(&self) -> Option<String> {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
    }

    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.open_path(&path);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    pub fn set_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error);
        cx.notify();
    }

    fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let format = format_for_path(path)?;
        let bytes = std::fs::read(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let text = String::from_utf8(bytes.clone())
            .map_err(|_| format!("{} is not valid UTF-8", path.display()))?;

        if let Some(old_path) = self.path.as_deref() {
            if old_path != path {
                self.monitor.forget(old_path);
            }
        }

        self.clear_history();
        self.path = Some(path.to_path_buf());
        self.format = Some(format);
        self.disk_text = text.clone();
        self.text = text;
        self.dirty = false;
        self.file_status = FileStatus::Current;
        self.monitor.observe(path, &bytes);
        self.reparse_and_cache(format);
        self.error = first_error(&self.diagnostics);
        self.revision += 1;
        Ok(())
    }

    pub fn new_at(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Err(error) = self.new_at_path(path) {
            self.error = Some(error);
        }
        cx.notify();
    }

    fn new_at_path(&mut self, path: PathBuf) -> Result<(), String> {
        let format = format_for_path(&path)?;
        if let Some(old_path) = self.path.as_deref() {
            self.monitor.forget(old_path);
        }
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
        self.clear_history();
        self.path = Some(path);
        self.format = Some(format);
        self.disk_text = String::new();
        self.text = text;
        self.dirty = true;
        self.file_status = FileStatus::Untracked;
        self.monitor.forget(self.path.as_deref().unwrap());
        self.reparse_and_cache(format);
        self.error = first_error(&self.diagnostics);
        self.revision += 1;
        Ok(())
    }

    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        if self.apply_user_text(text) {
            cx.notify();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_history.is_empty()
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.undo_inner();
        if changed {
            cx.notify();
        }
        changed
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.redo_inner();
        if changed {
            cx.notify();
        }
        changed
    }

    fn undo_inner(&mut self) -> bool {
        let Some(previous) = self.undo_history.pop() else {
            return false;
        };
        if previous == self.text {
            return false;
        }
        self.redo_history.push(self.text.clone());
        self.set_text_inner(previous);
        true
    }

    fn redo_inner(&mut self) -> bool {
        let Some(next) = self.redo_history.pop() else {
            return false;
        };
        if next == self.text {
            return false;
        }
        self.undo_history.push(self.text.clone());
        self.set_text_inner(next);
        true
    }

    fn apply_user_text(&mut self, text: String) -> bool {
        if self.text == text {
            return false;
        }
        self.undo_history.push(self.text.clone());
        if self.undo_history.len() > 128 {
            self.undo_history.remove(0);
        }
        self.redo_history.clear();
        self.set_text_inner(text)
    }

    fn clear_history(&mut self) {
        self.undo_history.clear();
        self.redo_history.clear();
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
                    self.parsed = Some(parsed);
                    self.rebuild_cache();
                }
                Err(_) => {
                    // Keep the last valid parsed tree visible while the user fixes
                    // a temporary syntax error in the source editor.
                }
            }
            self.error = first_error(&self.diagnostics);
        }
        self.revision += 1;
        true
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.save_inner();
        cx.notify();
        result
    }

    pub fn save_as(&mut self, path: PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        let result = self.save_as_inner(path);
        if let Err(error) = &result {
            self.error = Some(error.clone());
        }
        cx.notify();
        result
    }

    fn save_as_inner(&mut self, path: PathBuf) -> Result<(), String> {
        let Some(current_path) = self.path.clone() else {
            let message = "no open document to save as".to_string();
            self.error = Some(message.clone());
            return Err(message);
        };
        let Some(format) = self.format else {
            let message = "document has no model format".to_string();
            self.error = Some(message.clone());
            return Err(message);
        };
        let target_format = match format_for_path(&path) {
            Ok(target_format) => target_format,
            Err(error) => {
                self.error = Some(error.clone());
                return Err(error);
            }
        };
        if target_format != format {
            let expected_extension = match format {
                ModelFormat::QModel => "qmodel",
                ModelFormat::UModel => "umodel",
            };
            let message = format!(
                "save as target {} does not match open model format (.{expected_extension})",
                path.display()
            );
            self.error = Some(message.clone());
            return Err(message);
        }
        if path == current_path {
            return self.save_inner();
        }

        if let Err(error) = std::fs::write(&path, self.text.as_bytes()) {
            let message = format!("save as failed: {error}");
            self.error = Some(message.clone());
            return Err(message);
        }
        self.monitor.forget(&current_path);
        self.path = Some(path.clone());
        self.disk_text = self.text.clone();
        self.dirty = false;
        self.file_status = FileStatus::Current;
        self.monitor.observe(&path, self.text.as_bytes());
        self.error = first_error(&self.diagnostics);
        Ok(())
    }

    fn save_inner(&mut self) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            self.error = Some("no document to save".into());
            return Err(self.error.clone().unwrap());
        };
        if self.format.is_none() {
            self.error = Some("document has no model format".into());
            return Err(self.error.clone().unwrap());
        }

        match self.monitor.check(&path) {
            Ok(FileStatus::Changed) => {
                self.file_status = FileStatus::Changed;
                self.error = Some("external change detected; not overwriting".into());
                return Err(self.error.clone().unwrap());
            }
            Ok(FileStatus::Missing) => {
                self.file_status = FileStatus::Missing;
                self.error = Some("file missing; not overwriting".into());
                return Err(self.error.clone().unwrap());
            }
            Ok(status) => {
                self.file_status = status;
            }
            Err(error) => {
                self.file_status = FileStatus::Unreadable;
                self.error = Some(format!("cannot check file before save: {error}"));
                return Err(self.error.clone().unwrap());
            }
        }

        if let Err(error) = std::fs::write(&path, self.text.as_bytes()) {
            let message = format!("save failed: {error}");
            self.error = Some(message.clone());
            return Err(message);
        }
        self.disk_text = self.text.clone();
        self.dirty = false;
        self.file_status = FileStatus::Current;
        self.monitor.observe(&path, self.text.as_bytes());
        self.error = first_error(&self.diagnostics);
        Ok(())
    }

    pub fn poll_external(&mut self, cx: &mut Context<Self>) {
        if self.poll_external_inner() {
            cx.notify();
        }
    }

    fn poll_external_inner(&mut self) -> bool {
        let Some(path) = self.path.clone() else {
            return false;
        };
        let status = match self.monitor.check(&path) {
            Ok(status) => status,
            Err(_) => FileStatus::Unreadable,
        };
        let status_changed = self.file_status != status;
        self.file_status = status;

        if status == FileStatus::Changed && !self.dirty {
            return self.reload_from_disk_inner() || status_changed;
        }
        status_changed
    }

    fn reload_from_disk_inner(&mut self) -> bool {
        let Some(path) = self.path.clone() else {
            return false;
        };
        let Some(format) = self.format else {
            return false;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            self.file_status = FileStatus::Unreadable;
            return true;
        };
        let Ok(text) = String::from_utf8(bytes.clone()) else {
            self.file_status = FileStatus::Unreadable;
            return true;
        };
        self.monitor.observe(&path, &bytes);
        self.clear_history();
        self.disk_text = text.clone();
        self.text = text;
        self.dirty = false;
        self.file_status = FileStatus::Current;
        self.reparse_and_cache(format);
        self.error = first_error(&self.diagnostics);
        self.revision += 1;
        true
    }

    fn reparse_and_cache(&mut self, format: ModelFormat) {
        self.diagnostics = ModelCore::validate(format, &self.text);
        self.parsed = ModelCore::parse(format, &self.text).ok();
        self.rebuild_cache();
    }

    fn rebuild_cache(&mut self) {
        self.outline.clear();
        self.rendered.clear();
        self.render_targets.clear();
        let Some(parsed) = &self.parsed else {
            return;
        };
        match parsed {
            ParsedModel::QModel(doc) => {
                self.outline = qmodel_outline(doc, &mut self.rendered, &mut self.render_targets);
            }
            ParsedModel::UModel(doc) => {
                self.outline = umodel_outline(doc, &mut self.rendered, &mut self.render_targets);
            }
        }
    }
}

fn format_for_path(path: &Path) -> Result<ModelFormat, String> {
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

fn source_for_node(text: &str, node: &qxml::Node) -> String {
    source_lines(text, node.line, node.end_line)
}

fn source_for_umodel_node(text: &str, node: &uxml::Node) -> String {
    source_lines(text, node.line, node.end_line)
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

fn node_at_path(parsed: &ParsedModel, path: &[usize]) -> Option<usize> {
    let mut current = match parsed {
        ParsedModel::QModel(doc) => doc.root,
        ParsedModel::UModel(doc) => doc.root,
    };
    for &pos in path {
        current = match parsed {
            ParsedModel::QModel(doc) => *doc.nodes.get(current)?.children.get(pos)?,
            ParsedModel::UModel(doc) => *doc.nodes.get(current)?.children.get(pos)?,
        };
    }
    Some(current)
}

fn node_for_render_key(parsed: &ParsedModel, key: &str) -> Option<usize> {
    match parsed {
        ParsedModel::QModel(doc) => qmodel_node_for_key(doc, key),
        ParsedModel::UModel(doc) => umodel_core::find_node_by_key(doc, key),
    }
}

fn qmodel_node_for_key(doc: &qxml::Doc, key: &str) -> Option<usize> {
    (0..doc.nodes.len()).find(|&idx| ModelLayout::qmodel_node_key(doc, idx) == key)
}

fn outline_key_for_node(
    targets: &BTreeMap<String, RenderTarget>,
    node: usize,
    parent: impl Fn(usize) -> Option<usize>,
) -> Option<String> {
    let mut current = Some(node);
    while let Some(idx) = current {
        if let Some((key, _)) = targets.iter().find(|(_, target)| target.node == idx) {
            return Some(key.clone());
        }
        current = parent(idx);
    }
    None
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
    let mut cur = Some(idx);
    while let Some(i) = cur {
        if doc.nodes[i].tag == "class" {
            return Some(i);
        }
        cur = doc.nodes[i].parent;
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

enum QFileEntry {
    Other(OutlineNode),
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
    dirs: &mut HashMap<String, OutlineNode>,
    files: &[OutlineNode],
    children: &mut HashMap<Option<String>, Vec<QFileEntry>>,
) -> Option<OutlineNode> {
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

/// qmodel stores file entries as model children; derive the visible
/// directory/file hierarchy from their path prefixes, nesting files under
/// explicit `<file path="dir/"/>` markers.
fn nest_qmodel_file_children(root: &mut OutlineNode) {
    let prefix = format!("{}/file:", root.key);
    let mut dirs: HashMap<String, OutlineNode> = HashMap::new();
    let mut files: Vec<OutlineNode> = Vec::new();
    let mut entries: Vec<QFileEntry> = Vec::new();
    for child in std::mem::take(&mut root.children) {
        if let Some(path) = child.key.strip_prefix(&prefix) {
            let path = path.to_string();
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
                let Some(path) = files
                    .get(*ix)
                    .and_then(|file| file.key.strip_prefix(&prefix))
                else {
                    root_entries.push(entry);
                    continue;
                };
                if let Some(parent) = parent_q_dir(path, &dir_paths) {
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

fn qmodel_outline(
    doc: &qxml::Doc,
    rendered: &mut BTreeMap<String, String>,
    targets: &mut BTreeMap<String, RenderTarget>,
) -> Vec<OutlineNode> {
    fn enclosing_statechart(doc: &qxml::Doc, idx: usize) -> Option<(usize, usize)> {
        let mut cur = Some(idx);
        while let Some(i) = cur {
            match doc.nodes[i].tag.as_str() {
                "statechart" => {
                    return doc.nodes[i]
                        .parent
                        .filter(|&p| doc.nodes[p].tag == "class")
                        .map(|p| (p, i));
                }
                "class" => {
                    return qxml::kids(doc, i, "statechart")
                        .into_iter()
                        .next()
                        .map(|sc| (i, sc));
                }
                _ => cur = doc.nodes[i].parent,
            }
        }
        None
    }
    fn walk(
        doc: &qxml::Doc,
        idx: usize,
        parent_key: &str,
        rendered: &mut BTreeMap<String, String>,
        targets: &mut BTreeMap<String, RenderTarget>,
    ) -> OutlineNode {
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
        let key_tail = if tag == "model" {
            "root".to_string()
        } else if tag == "file" {
            path.to_string()
        } else if name.is_empty() {
            let ordinal = doc.nodes[idx]
                .parent
                .and_then(|parent| {
                    doc.nodes[parent]
                        .children
                        .iter()
                        .copied()
                        .filter(|&child| doc.nodes[child].tag == tag)
                        .position(|child| child == idx)
                })
                .unwrap_or(0);
            ordinal.to_string()
        } else {
            name.to_string()
        };
        let key = format!("{parent_key}/{tag}:{key_tail}");
        let _ = rendered.insert(key.clone(), source_for_node(&doc.text, node));

        let enclosing = enclosing_statechart(doc, idx);
        let resolved = enclosing.or_else(|| first_statechart_in(doc, idx));
        let (class_node, statechart_node) = match resolved {
            Some((class_node, statechart_node)) => (Some(class_node), Some(statechart_node)),
            None => (None, None),
        };
        let layout_key = match statechart_node {
            Some(sc) if tag == "statechart" || tag == "class" || enclosing.is_none() => {
                ModelLayout::qmodel_node_key(doc, sc)
            }
            _ => ModelLayout::qmodel_node_key(doc, idx),
        };
        let _ = targets.insert(
            key.clone(),
            RenderTarget {
                node: idx,
                class_node,
                statechart_node,
                layout_key,
            },
        );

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
            .map(|child| walk(doc, child, &key, rendered, targets))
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
        OutlineNode {
            key,
            kind,
            label,
            meta,
            children,
            has_statechart,
        }
    }

    let root = doc.root;
    let mut outline = walk(doc, root, "qmodel", rendered, targets);
    nest_qmodel_file_children(&mut outline);
    vec![outline]
}

fn umodel_outline(
    doc: &uxml::Doc,
    rendered: &mut BTreeMap<String, String>,
    targets: &mut BTreeMap<String, RenderTarget>,
) -> Vec<OutlineNode> {
    fn walk(
        doc: &uxml::Doc,
        idx: usize,
        parent_key: &str,
        rendered: &mut BTreeMap<String, String>,
        targets: &mut BTreeMap<String, RenderTarget>,
    ) -> OutlineNode {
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
        let key_part = if !name.is_empty() {
            name.to_string()
        } else {
            let ordinal = doc.nodes[idx]
                .parent
                .and_then(|parent| {
                    doc.nodes[parent]
                        .children
                        .iter()
                        .copied()
                        .filter(|&child| doc.nodes[child].tag == tag)
                        .position(|child| child == idx)
                })
                .unwrap_or(0);
            ordinal.to_string()
        };
        let key = format!("{parent_key}/{tag}:{key_part}");
        let _ = rendered.insert(key.clone(), source_for_umodel_node(&doc.text, node));
        let _ = targets.insert(
            key.clone(),
            RenderTarget {
                node: idx,
                class_node: None,
                statechart_node: None,
                layout_key: ModelLayout::umodel_node_key(doc, idx),
            },
        );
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
                .map(|child| walk(doc, child, &key, rendered, targets))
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
        OutlineNode {
            key,
            kind,
            label,
            meta,
            children,
            has_statechart: false,
        }
    }

    let root = doc.root;
    doc.nodes[root]
        .children
        .iter()
        .copied()
        .filter(|&child| {
            matches!(
                doc.nodes[child].tag.as_str(),
                "package" | "subsystem" | "component" | "interface" | "attribute" | "operation"
            )
        })
        .map(|child| walk(doc, child, "umodel", rendered, targets))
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
        if let Some(from) = uxml::attr(doc, node, "from") {
            push_inspector_field(&mut fields, "From", from);
        }
        if let Some(to) = uxml::attr(doc, node, "to") {
            push_inspector_field(&mut fields, "To", to);
        }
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{DocumentSession, OutlineNode, RenderSnapshot};
    use crate::application::file_monitor::FileStatus;
    use crate::application::model_editing::{ElementAction, ModelEditKind};
    use crate::application::model_layout::{ModelLayout, QModelRowKind};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_path(ext: &str) -> PathBuf {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sm_hub_session_{}_{id}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join(format!("model.{ext}"))
    }

    fn open_session(path: &PathBuf) -> DocumentSession {
        let mut session = DocumentSession::new();
        session.open_path(path).unwrap();
        session
    }

    fn flatten(nodes: &[OutlineNode]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for node in nodes {
            out.push((node.key.clone(), node.label.clone()));
            out.extend(flatten(&node.children));
        }
        out
    }

    #[test]
    fn opens_qmodel_and_builds_outline_and_render_text() {
        let path = temp_path("qmodel");
        fs::write(
            &path,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle"/>
</statechart>
</class>
</package>
</model>
"#,
        )
        .unwrap();
        let session = open_session(&path);
        assert_eq!(session.file_status(), FileStatus::Current);
        assert!(!session.dirty());
        let outline = session.outline();
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].label, "model");
        assert_eq!(outline[0].meta, "qmodel");
        let package = &outline[0].children[0];
        assert_eq!(package.label, "Demo");
        assert_eq!(package.meta, "package");
        let class = &package.children[0];
        assert_eq!(class.label, "Flow");
        assert_eq!(class.meta, "class");
        assert!(class.has_statechart);
        let sm = class
            .children
            .iter()
            .find(|node| node.label == "SM")
            .expect("statechart node");
        assert_eq!(sm.meta, "FlowEvt");
        let statechart_key = sm.key.clone();
        let package_info = session.selection_info(&package.key).unwrap();
        assert_eq!(package_info.title, "package Demo");
        assert!(
            package_info
                .fields
                .contains(&("Kind".into(), "package".into()))
        );
        let class_info = session
            .selection_info(&class.key)
            .expect("class inspector info");
        assert_eq!(class_info.title, "class Flow");
        let statechart_info = session
            .selection_info(&statechart_key)
            .expect("statechart inspector info");
        assert_eq!(statechart_info.title, "SM (statechart)");
        assert!(
            statechart_info
                .fields
                .contains(&("Event type".into(), "FlowEvt".into()))
        );
        assert_eq!(session.render_title(&package.key).as_deref(), Some("Flow"));
        assert_eq!(session.render_title(&class.key).as_deref(), Some("Flow"));
        assert_eq!(
            session.render_title(&statechart_key).as_deref(),
            Some("Flow")
        );
        let flat = flatten(&outline);
        assert!(flat.iter().any(|(_, label)| label == "Flow"));
        let rendered = session.render_node(&statechart_key).unwrap();
        assert!(rendered.contains("<statechart evt=\"FlowEvt\">"));
        assert!(rendered.contains("<state name=\"idle\"/>"));
        let snapshot = session.render_snapshot(&statechart_key).unwrap();
        assert!(matches!(
            snapshot,
            RenderSnapshot::Statechart {
                class_node: _,
                statechart_node: _,
                ..
            }
        ));
        assert!(matches!(
            session.render_snapshot(&outline[0].key),
            Some(RenderSnapshot::Statechart { .. })
        ));
        let class_key = flat
            .iter()
            .find(|(_, label)| label == "Flow")
            .unwrap()
            .0
            .clone();
        let Some(RenderSnapshot::Statechart {
            doc,
            class_node,
            statechart_node,
            ..
        }) = session.render_snapshot(&class_key)
        else {
            panic!("class with statechart should render the scoped statechart");
        };
        let statechart_layout = ModelLayout::statechart_layout(
            &doc,
            class_node,
            statechart_node,
            &std::collections::HashSet::new(),
        );
        assert!(
            statechart_layout
                .rows
                .iter()
                .any(|row| { row.kind == QModelRowKind::State })
        );
        assert!(statechart_layout.rows.iter().all(|row| {
            !matches!(
                row.kind,
                QModelRowKind::Package
                    | QModelRowKind::Class
                    | QModelRowKind::Attribute
                    | QModelRowKind::Operation
            )
        }));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn opens_umodel_and_builds_outline() {
        let path = temp_path("umodel");
        fs::write(
            &path,
            r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
        <component name="Panel"/>
    </package>
    <dependency from="App::Window" to="App::Panel" label="calls"/>
</umodel>
"#,
        )
        .unwrap();
        let session = open_session(&path);
        let outline = session.outline();
        assert_eq!(outline[0].label, "App");
        assert_eq!(outline[0].meta, "package");
        assert_eq!(session.initial_render_key(), Some(outline[0].key.clone()));
        let children: Vec<_> = outline[0]
            .children
            .iter()
            .map(|n| n.label.as_str())
            .collect();
        assert_eq!(children, vec!["Window", "Panel"]);
        assert_eq!(
            session.render_title(&outline[0].key).as_deref(),
            Some("model.umodel")
        );
        assert_eq!(
            session.render_title(&outline[0].children[0].key).as_deref(),
            Some("model.umodel")
        );
        assert!(
            session
                .render_node(&outline[0].key)
                .unwrap()
                .contains("<package name=\"App\">")
        );
        assert!(matches!(
            session.render_snapshot(&outline[0].key),
            Some(RenderSnapshot::UModelLayout { .. })
        ));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn initial_render_key_is_for_umodel_and_empty_umodel_uses_document_key() {
        let qpath = temp_path("qmodel");
        fs::write(
            &qpath,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo"><class name="Flow"/></package>
</model>
"#,
        )
        .unwrap();
        let qsession = open_session(&qpath);
        assert_eq!(qsession.initial_render_key(), None);

        let upath = temp_path("umodel");
        fs::write(
            &upath,
            r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App"/>
</umodel>
"#,
        )
        .unwrap();
        let usession = open_session(&upath);
        assert_eq!(
            usession.initial_render_key(),
            Some(usession.outline()[0].key.clone())
        );

        let empty_path = temp_path("umodel");
        fs::write(
            &empty_path,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\n<umodel format=\"umodel-1\"/>\n",
        )
        .unwrap();
        let empty = open_session(&empty_path);
        assert_eq!(empty.initial_render_key().as_deref(), Some("umodel"));
        assert!(matches!(
            empty.render_snapshot("umodel"),
            Some(RenderSnapshot::UModelLayout { .. })
        ));
        assert_eq!(
            empty.render_title("umodel").as_deref(),
            Some("model.umodel")
        );

        fs::remove_dir_all(qpath.parent().unwrap()).unwrap();
        fs::remove_dir_all(upath.parent().unwrap()).unwrap();
        fs::remove_dir_all(empty_path.parent().unwrap()).unwrap();
    }

    #[test]
    fn umodel_outline_includes_interface_members_and_meta() {
        let path = temp_path("umodel");
        fs::write(
            &path,
            r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <interface name="IContract" role="requires">
            <attribute name="limit" type="u16"/>
            <operation name="run" type="bool"/>
        </interface>
    </package>
</umodel>
"#,
        )
        .unwrap();
        let session = open_session(&path);
        let outline = session.outline();
        assert_eq!(outline[0].children[0].label, "IContract");
        assert_eq!(outline[0].children[0].meta, "interface · requires");
        let members: Vec<_> = outline[0].children[0]
            .children
            .iter()
            .map(|node| (node.label.as_str(), node.meta.as_str()))
            .collect();
        assert_eq!(members, vec![("limit", "u16"), ("run", "bool")]);
        let interface = &outline[0].children[0];
        let info = session
            .selection_info(&interface.key)
            .expect("interface inspector info");
        assert_eq!(info.title, "interface IContract");
        assert!(info.fields.contains(&("Role".into(), "requires".into())));
        let member_info = session
            .selection_info(&interface.children[0].key)
            .expect("member inspector info");
        assert_eq!(member_info.title, "attribute limit");
        assert!(member_info.fields.contains(&("Type".into(), "u16".into())));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn edits_stay_in_memory_until_save_and_external_change_reloads_when_clean() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow"/>
</package>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);

        let edited = original.replace("Flow", "Flow2");
        session.set_text_inner(edited.clone());
        assert!(session.dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        assert!(session.save_inner().is_ok());
        assert!(!session.dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);

        let external = edited.replace("Flow2", "External");
        fs::write(&path, &external).unwrap();
        assert!(session.poll_external_inner());
        assert_eq!(session.text(), external);
        assert_eq!(session.file_status(), FileStatus::Current);

        // A dirty local edit must not be overwritten by an external change.
        session.set_text_inner(external.replace("External", "Local"));
        fs::write(&path, &edited).unwrap();
        assert!(session.poll_external_inner());
        assert_eq!(session.file_status(), FileStatus::Changed);
        assert_eq!(session.text(), external.replace("External", "Local"));
        assert!(session.save_inner().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), edited);

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn render_row_keys_resolve_inspector_and_outline_owner() {
        let qpath = temp_path("qmodel");
        let qtext = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle">
<tran trig="START" target="running"/>
</state>
<state name="running"/>
</statechart>
</class>
</package>
</model>
"#;
        fs::write(&qpath, qtext).unwrap();
        let qsession = open_session(&qpath);
        let qdoc = qmodel_core::xml::parse(qtext).unwrap();
        let idle_node = (0..qdoc.nodes.len())
            .find(|&idx| {
                qdoc.nodes[idx].tag == "state"
                    && qmodel_core::xml::attr(&qdoc, idx, "name") == Some("idle")
            })
            .expect("idle state node");
        let idle_key = ModelLayout::qmodel_node_key(&qdoc, idle_node);
        let idle_info = qsession
            .selection_info(&idle_key)
            .expect("render row selection info");
        assert_eq!(idle_info.title, "state idle");
        assert!(idle_info.fields.contains(&("Kind".into(), "state".into())));
        let qoutline = qsession.outline();
        let statechart_key = qoutline[0].children[0].children[0]
            .children
            .iter()
            .find(|node| node.label == "SM")
            .expect("statechart outline node")
            .key
            .clone();
        assert_eq!(
            qsession.outline_key_for_render_key(&idle_key),
            Some(statechart_key)
        );

        let upath = temp_path("umodel");
        let utext = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
        <component name="Panel"/>
    </package>
    <dependency from="App::Window" to="App::Panel" label="calls"/>
</umodel>
"#;
        fs::write(&upath, utext).unwrap();
        let usession = open_session(&upath);
        let udoc = umodel_core::xml::parse(utext).unwrap();
        let window_node = (0..udoc.nodes.len())
            .find(|&idx| {
                udoc.nodes[idx].tag == "component"
                    && umodel_core::xml::attr(&udoc, idx, "name") == Some("Window")
            })
            .expect("window component node");
        let window_key = ModelLayout::umodel_node_key(&udoc, window_node);
        let window_info = usession
            .selection_info(&window_key)
            .expect("umodel render row selection info");
        assert_eq!(window_info.title, "component Window");
        let uoutline = usession.outline();
        assert_eq!(
            usession.outline_key_for_render_key(&window_key),
            Some(uoutline[0].children[0].key.clone())
        );

        fs::remove_dir_all(qpath.parent().unwrap()).unwrap();
        fs::remove_dir_all(upath.parent().unwrap()).unwrap();
    }

    #[test]
    fn inspector_field_edit_updates_working_text_and_saves_later() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
</class>
</package>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let outline = session.outline();
        let attribute_key = outline[0].children[0].children[0].children[0].key.clone();
        let info = session.selection_info(&attribute_key).unwrap();
        let edits: Vec<_> = info
            .edits
            .iter()
            .map(|edit| (edit.label.as_str(), edit.value.as_str()))
            .collect();
        assert!(edits.contains(&("Type", "u8")), "{edits:?}");

        session
            .apply_selection_edit_inner(&attribute_key, ModelEditKind::Attribute("type"), "u16")
            .unwrap();
        assert!(session.dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert!(
            session
                .text()
                .contains("<attribute name=\"mode\" type=\"u16\"/>")
        );
        let info = session.selection_info(&attribute_key).unwrap();
        assert!(
            info.edits
                .iter()
                .any(|edit| edit.label == "Type" && edit.value == "u16")
        );
        assert!(
            info.fields
                .contains(&("Type".to_string(), "u16".to_string()))
        );

        session
            .apply_selection_edit_inner(
                &attribute_key,
                ModelEditKind::Block("doc"),
                "Main mode.\nSecond line.",
            )
            .unwrap();
        assert!(session.text().contains("Main mode."));
        assert!(session.dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);

        session.save_inner().unwrap();
        assert!(!session.dirty());
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("<attribute name=\"mode\" type=\"u16\">"));
        assert!(saved.contains("Main mode."));
        assert!(
            super::ModelCore::validate(crate::application::model_core::ModelFormat::QModel, &saved)
                .iter()
                .all(|diagnostic| diagnostic.severity
                    != crate::application::model_core::DiagnosticSeverity::Error)
        );

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn inspector_rename_remaps_selection_keys_without_clearing_selection() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
</class>
</package>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let outline = session.outline();
        let class_node = &outline[0].children[0].children[0];
        let old_outline_key = class_node.children[0].key.clone();
        let old_render_key = ModelLayout::qmodel_node_key(
            match session.parsed.as_ref().unwrap() {
                crate::application::model_core::ParsedModel::QModel(doc) => doc,
                _ => unreachable!(),
            },
            session.selection_node(&old_outline_key).unwrap(),
        );

        session
            .apply_selection_edit_inner(
                &old_outline_key,
                ModelEditKind::Attribute("name"),
                "renamed",
            )
            .unwrap();
        let remap = session.selection_remap().expect("selection remap");
        let new_outline_key = session.outline()[0].children[0].children[0].children[0]
            .key
            .clone();
        assert_eq!(
            remap.remap_key(Some(&old_outline_key)),
            Some(new_outline_key.clone())
        );
        assert_eq!(
            remap.remap_key(Some(&old_render_key)),
            Some("package:Demo/class:Flow/attribute:renamed".to_string())
        );
        assert!(session.selection_info(&new_outline_key).is_some());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn operation_code_edit_keeps_render_window_key_resolvable() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<operation name="run" type="void"/>
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle"/>
</statechart>
</class>
</package>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let outline = session.outline();
        let class_node = &outline[0].children[0].children[0];
        let operation_key = class_node
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::Operation)
            .unwrap()
            .key
            .clone();
        let statechart_key = class_node
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::Statechart)
            .unwrap()
            .key
            .clone();
        let render_key = match session.render_snapshot(&statechart_key).unwrap() {
            super::RenderSnapshot::Statechart { selected_key, .. } => selected_key,
            _ => panic!("statechart snapshot expected"),
        };

        session
            .apply_selection_edit_inner(
                &operation_key,
                ModelEditKind::Block("code"),
                "return 1;",
            )
            .unwrap();

        let outline = session.outline();
        let statechart_after = outline[0].children[0].children[0]
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::Statechart)
            .unwrap();
        assert_eq!(statechart_after.key, statechart_key);
        assert!(session.render_snapshot(&statechart_key).is_some());
        assert!(session.render_snapshot(&render_key).is_some());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn undo_redo_history_tracks_user_edits_save_keeps_it_and_reload_clears_it() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
</class>
</package>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let outline = session.outline();
        let attribute_key = outline[0].children[0].children[0].children[0].key.clone();
        assert!(!session.can_undo());
        assert!(!session.can_redo());

        session
            .apply_selection_edit_inner(&attribute_key, ModelEditKind::Attribute("type"), "u16")
            .unwrap();
        assert!(session.can_undo());
        assert!(!session.can_redo());
        assert!(session.text().contains("type=\"u16\""));
        assert!(session.dirty());

        session
            .apply_selection_edit_inner(&attribute_key, ModelEditKind::Block("doc"), "Mode docs.")
            .unwrap();
        assert!(session.text().contains("Mode docs."));

        assert!(session.undo_inner());
        assert!(session.text().contains("type=\"u16\""));
        assert!(!session.text().contains("Mode docs."));
        assert!(session.can_redo());

        assert!(session.undo_inner());
        assert_eq!(session.text(), original);
        assert!(!session.dirty());
        assert!(session.can_redo());

        assert!(session.redo_inner());
        assert!(session.text().contains("type=\"u16\""));
        session.save_inner().unwrap();
        assert!(!session.dirty());
        assert!(session.can_undo());

        // A clean document reloads an external edit and clears history.
        let external = session.text().replace("u16", "u64");
        fs::write(&path, &external).unwrap();
        assert!(session.poll_external_inner());
        assert_eq!(session.text(), external);
        assert!(!session.can_undo());
        assert!(!session.can_redo());

        // A new user edit clears redo.
        session
            .apply_selection_edit_inner(&attribute_key, ModelEditKind::Attribute("type"), "u32")
            .unwrap();
        assert!(session.undo_inner());
        assert!(session.can_redo());
        session
            .apply_selection_edit_inner(&attribute_key, ModelEditKind::Attribute("type"), "u16")
            .unwrap();
        assert!(!session.can_redo());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn inspector_umodel_role_and_relation_label_edit_round_trip() {
        let path = temp_path("umodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <interface name="IContract" role="provides"/>
        <component name="Window"/>
    </package>
    <dependency from="App::Window" to="App::IContract" label="lends"/>
</umodel>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let outline = session.outline();
        let interface_key = outline[0].children[0].key.clone();
        let info = session.selection_info(&interface_key).unwrap();
        assert!(
            info.edits
                .iter()
                .any(|edit| edit.label == "Role" && edit.value == "provides")
        );
        session
            .apply_selection_edit_inner(
                &interface_key,
                ModelEditKind::Attribute("role"),
                "requires",
            )
            .unwrap();
        assert!(session.text().contains("role=\"requires\""));
        assert!(session.dirty());

        let doc = umodel_core::xml::parse(&session.text()).unwrap();
        let dependency_node = (0..doc.nodes.len())
            .find(|&idx| doc.nodes[idx].tag == "dependency")
            .unwrap();
        let dependency_key = ModelLayout::umodel_node_key(&doc, dependency_node);
        let dependency_info = session.selection_info(&dependency_key).unwrap();
        assert!(
            dependency_info
                .edits
                .iter()
                .any(|edit| edit.label == "Label" && edit.value == "lends")
        );
        session
            .apply_selection_edit_inner(&dependency_key, ModelEditKind::Attribute("label"), "calls")
            .unwrap();
        assert!(
            session.text().contains(
                "<dependency from=\"App::Window\" to=\"App::IContract\" label=\"calls\"/>"
            )
        );
        session.save_inner().unwrap();
        assert!(!session.dirty());
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("label=\"calls\"")
        );

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn qmodel_outline_actions_and_move_update_working_text() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="First">
<class name="Flow">
<operation name="update" type="void"/>
</class>
</package>
<package name="Second"/>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let outline = session.outline();
        assert_eq!(
            outline[0].kind,
            crate::application::document_session::OutlineKind::Model
        );
        let model_key = outline[0].key.clone();
        session
            .apply_element_action_inner(&model_key, ElementAction::AddFile)
            .unwrap();
        assert!(session.dirty());
        assert!(session.text().contains("<file path=\"new_file.rs\"/>"));
        assert!(
            session.outline()[0]
                .children
                .iter()
                .any(|node| node.kind == crate::application::document_session::OutlineKind::File)
        );
        session
            .apply_element_action_inner(&model_key, ElementAction::AddPackage)
            .unwrap();
        assert!(session.text().contains("<package name=\"NewPackage\"/>"));
        session
            .apply_element_action_inner(&model_key, ElementAction::AddDirectory)
            .unwrap();
        assert!(session.text().contains("<file path=\"new_dir/\"/>"));
        assert!(session.outline()[0].children.iter().any(|node| {
            node.kind == crate::application::document_session::OutlineKind::Directory
        }));
        let directory_key = session.outline()[0]
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::Directory)
            .unwrap()
            .key
            .clone();
        assert_eq!(
            session.path_text_for_key(&directory_key).as_deref(),
            Some("new_dir/")
        );
        session
            .rename_file_path_inner(&directory_key, "new_dir.rs")
            .unwrap();
        assert!(session.text().contains("<file path=\"new_dir.rs\"/>"));
        assert!(session.outline()[0].children.iter().any(|node| {
            node.kind == crate::application::document_session::OutlineKind::File
                && node.meta == "file"
        }));

        let outline = session.outline();
        let package_key = outline[0].children[0].key.clone();
        let operation_key = outline[0].children[0].children[0].children[0].key.clone();
        let info = session.selection_info(&operation_key).unwrap();
        assert!(info.edits.iter().any(|edit| edit.label == "Name"));
        assert!(info.edits.iter().any(|edit| edit.label == "Return type"));
        assert!(
            info.edits
                .iter()
                .any(|edit| edit.target == ModelEditKind::Params)
        );
        session
            .apply_selection_edit_inner(
                &operation_key,
                ModelEditKind::Params,
                "mode: u8, count: u16",
            )
            .unwrap();
        assert!(
            session
                .text()
                .contains("<param name=\"mode\" type=\"u8\"/>")
        );
        assert!(
            session
                .text()
                .contains("<param name=\"count\" type=\"u16\"/>")
        );

        assert_eq!(session.can_move_selection(&package_key), (false, true));
        session.move_selection_inner(&package_key, 1).unwrap();
        assert!(
            session.text().find("name=\"Second\"").unwrap()
                < session.text().find("name=\"First\"").unwrap()
        );
        assert!(session.dirty());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn qmodel_outline_nests_files_under_directory_and_drag_reparents_path() {
        let path = temp_path("qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<file path="docs/"/>
<file path="main.rs"/>
</model>
"#;
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let model = session.outline()[0].clone();
        let dir = model
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::Directory)
            .unwrap()
            .clone();
        let file = model
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::File)
            .unwrap()
            .clone();
        assert!(dir.children.is_empty());

        session
            .reparent_file_path_inner(&file.key, &dir.key)
            .unwrap();
        assert!(session.text().contains("<file path=\"docs/main.rs\"/>"));
        assert!(!session.text().contains("<file path=\"main.rs\"/>"));
        let outline = session.outline();
        let model = &outline[0];
        let dir = model
            .children
            .iter()
            .find(|node| node.kind == crate::application::document_session::OutlineKind::Directory)
            .unwrap();
        assert_eq!(dir.children.len(), 1);
        assert_eq!(
            dir.children[0].kind,
            crate::application::document_session::OutlineKind::File
        );
        assert_eq!(dir.children[0].label, "main.rs");

        let file = dir.children[0].clone();
        let model_key = model.key.clone();
        session
            .reparent_file_path_inner(&file.key, &model_key)
            .unwrap();
        assert!(session.text().contains("<file path=\"main.rs\"/>"));
        let outline = session.outline();
        assert!(
            outline[0]
                .children
                .iter()
                .any(|node| node.kind == crate::application::document_session::OutlineKind::File)
        );

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn invalid_inspector_edit_target_keeps_text_and_reports_error() {
        let path = temp_path("qmodel");
        let original = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\"/>\n";
        fs::write(&path, original).unwrap();
        let mut session = open_session(&path);
        let result = session.apply_selection_edit_inner(
            "missing-key",
            ModelEditKind::Attribute("evt"),
            "Evt",
        );
        assert!(result.is_err());
        assert_eq!(session.text(), original);
        assert!(!session.dirty());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn save_as_writes_new_qmodel_and_updates_session_state() {
        let old_path = temp_path("qmodel");
        let new_path = old_path.with_file_name("renamed.qmodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
</class>
</package>
</model>
"#;
        fs::write(&old_path, original).unwrap();
        let mut session = open_session(&old_path);
        let attribute_key = session.outline()[0].children[0].children[0].children[0]
            .key
            .clone();
        session
            .apply_selection_edit_inner(&attribute_key, ModelEditKind::Attribute("type"), "u16")
            .unwrap();
        assert!(session.dirty());
        assert!(session.can_undo());
        let expected = session.text().to_string();
        let revision = session.revision();

        session.save_as_inner(new_path.clone()).unwrap();

        assert_eq!(session.path(), Some(new_path.as_path()));
        assert_eq!(session.text(), expected);
        assert_eq!(fs::read_to_string(&new_path).unwrap(), expected);
        assert_eq!(fs::read_to_string(&old_path).unwrap(), original);
        assert!(!session.dirty());
        assert_eq!(session.file_status(), FileStatus::Current);
        assert_eq!(
            session.monitor.check(&new_path).unwrap(),
            FileStatus::Current
        );
        assert_eq!(
            session.monitor.check(&old_path).unwrap(),
            FileStatus::Untracked
        );
        assert!(session.can_undo());
        assert_eq!(session.revision(), revision);

        fs::remove_dir_all(old_path.parent().unwrap()).unwrap();
    }

    #[test]
    fn save_as_rejects_mismatched_extension_without_writing_target() {
        let old_path = temp_path("qmodel");
        let target_path = old_path.with_file_name("renamed.umodel");
        let original = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo"/>
</model>
"#;
        fs::write(&old_path, original).unwrap();
        let mut session = open_session(&old_path);
        assert!(session.set_text_inner(original.replace("Demo", "Changed")));
        let expected = session.text().to_string();
        let revision = session.revision();

        let result = session.save_as_inner(target_path.clone());

        assert!(result.is_err());
        assert!(
            session
                .error()
                .is_some_and(|error| error.contains("does not match open model format")),
            "{:?}",
            session.error()
        );
        assert!(!target_path.exists());
        assert_eq!(session.path(), Some(old_path.as_path()));
        assert_eq!(session.text(), expected);
        assert!(session.dirty());
        assert_eq!(session.revision(), revision);
        assert_eq!(fs::read_to_string(&old_path).unwrap(), original);

        fs::remove_dir_all(old_path.parent().unwrap()).unwrap();
    }
}
