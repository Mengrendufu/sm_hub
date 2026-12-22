//! Pure model editing backend: applies one field edit to model text and
//! returns canonical model text. No files, GPUI, or session state.

use std::collections::HashSet;
use std::fmt;

use qmodel_core::xml as qxml;
use umodel_core::xml as uxml;

use crate::application::model_core::{ModelFormat, ParsedModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEditKind {
    Attribute(&'static str),
    Block(&'static str),
    Params,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementAction {
    AddPackage,
    AddDirectory,
    AddFile,
    AddPeerState,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorEdit {
    pub label: String,
    pub target: ModelEditKind,
    pub value: String,
    pub multiline: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEditSpec {
    pub path: Vec<usize>,
    pub target: ModelEditKind,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEditError {
    pub message: String,
}

impl fmt::Display for ModelEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelEditError {}

fn edit_error(message: impl Into<String>) -> ModelEditError {
    ModelEditError {
        message: message.into(),
    }
}

/// Returns the child-index path from the document root to `node`. The path is
/// stable across attribute/block edits because it is structural, not keyed by
/// display names.
pub fn path_for_node(parsed: &ParsedModel, node: usize) -> Option<Vec<usize>> {
    match parsed {
        ParsedModel::QModel(doc) => q_path_for_node(doc, node),
        ParsedModel::UModel(doc) => u_path_for_node(doc, node),
    }
}

fn q_path_for_node(doc: &qxml::Doc, node: usize) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut current = node;
    if current >= doc.nodes.len() {
        return None;
    }
    while let Some(parent) = doc.nodes[current].parent {
        let pos = doc.nodes[parent]
            .children
            .iter()
            .position(|&child| child == current)?;
        path.push(pos);
        current = parent;
    }
    path.reverse();
    Some(path)
}

fn u_path_for_node(doc: &uxml::Doc, node: usize) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut current = node;
    if current >= doc.nodes.len() {
        return None;
    }
    while let Some(parent) = doc.nodes[current].parent {
        let pos = doc.nodes[parent]
            .children
            .iter()
            .position(|&child| child == current)?;
        path.push(pos);
        current = parent;
    }
    path.reverse();
    Some(path)
}

/// Editable Inspector fields for the selected node. Fields intentionally exclude
/// display names and reference attributes for the first editing slice.
pub fn editable_fields(parsed: &ParsedModel, node: usize) -> Vec<InspectorEdit> {
    match parsed {
        ParsedModel::QModel(doc) => qmodel_editable_fields(doc, node),
        ParsedModel::UModel(doc) => umodel_editable_fields(doc, node),
    }
}

fn qmodel_attr(doc: &qxml::Doc, node: usize, attr: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Attribute(static_attr_name(attr)),
        value: qxml::attr(doc, node, attr).unwrap_or("").to_string(),
        multiline: false,
    }
}

fn qmodel_block(doc: &qxml::Doc, node: usize, tag: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Block(static_block_name(tag)),
        value: qxml::block_text(doc, node, tag).unwrap_or_default(),
        multiline: true,
    }
}

fn qmodel_params_edit(doc: &qxml::Doc, node: usize) -> InspectorEdit {
    let value = qxml::kids(doc, node, "param")
        .into_iter()
        .filter_map(|p| {
            let name = qxml::attr(doc, p, "name").unwrap_or("").trim();
            let ty = qxml::attr(doc, p, "type").unwrap_or("").trim();
            if name.is_empty() && ty.is_empty() {
                None
            } else if ty.is_empty() {
                Some(name.to_string())
            } else if name.is_empty() {
                Some(ty.to_string())
            } else {
                Some(format!("{name}: {ty}"))
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    InspectorEdit {
        label: "Params (name: type, ...)".to_string(),
        target: ModelEditKind::Params,
        value,
        multiline: false,
    }
}

fn qmodel_editable_fields(doc: &qxml::Doc, node: usize) -> Vec<InspectorEdit> {
    let Some(n) = doc.nodes.get(node) else {
        return Vec::new();
    };
    match n.tag.as_str() {
        "package" | "class" | "statechart" => {
            let mut edits = Vec::new();
            if n.tag == "statechart" {
                edits.push(qmodel_attr(doc, node, "evt", "Event type"));
            }
            edits.push(qmodel_block(doc, node, "doc", "Doc"));
            edits
        }
        "attribute" => vec![
            qmodel_attr(doc, node, "type", "Type"),
            qmodel_attr(doc, node, "visibility", "Visibility"),
            qmodel_attr(doc, node, "modifiers", "Modifiers"),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "operation" => vec![
            qmodel_attr(doc, node, "name", "Name"),
            qmodel_attr(doc, node, "type", "Return type"),
            qmodel_params_edit(doc, node),
            qmodel_attr(doc, node, "visibility", "Visibility"),
            qmodel_attr(doc, node, "modifiers", "Modifiers"),
            qmodel_block(doc, node, "doc", "Doc"),
            qmodel_block(doc, node, "code", "Code"),
        ],
        "state" => vec![
            qmodel_block(doc, node, "entry", "Entry"),
            qmodel_block(doc, node, "exit", "Exit"),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "initial" => vec![qmodel_block(doc, node, "action", "Action")],
        "history" => vec![
            qmodel_attr(doc, node, "type", "History type"),
            qmodel_block(doc, node, "action", "Action"),
        ],
        "tran" => vec![
            qmodel_block(doc, node, "guard", "Guard"),
            qmodel_block(doc, node, "action", "Action"),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "choice" => vec![qmodel_block(doc, node, "guard", "Guard")],
        "else" => vec![qmodel_block(doc, node, "action", "Action")],
        _ => Vec::new(),
    }
}

fn umodel_attr(doc: &uxml::Doc, node: usize, attr: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Attribute(static_attr_name(attr)),
        value: uxml::attr(doc, node, attr).unwrap_or("").to_string(),
        multiline: false,
    }
}

fn umodel_block(doc: &uxml::Doc, node: usize, tag: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Block(static_block_name(tag)),
        value: uxml::block_text(doc, node, tag).unwrap_or_default(),
        multiline: true,
    }
}

fn umodel_editable_fields(doc: &uxml::Doc, node: usize) -> Vec<InspectorEdit> {
    let Some(n) = doc.nodes.get(node) else {
        return Vec::new();
    };
    match n.tag.as_str() {
        "package" | "subsystem" | "component" => vec![umodel_block(doc, node, "note", "Note")],
        "interface" => vec![
            umodel_attr(doc, node, "role", "Role"),
            umodel_block(doc, node, "note", "Note"),
        ],
        "attribute" | "operation" => vec![
            umodel_attr(doc, node, "type", "Type"),
            umodel_block(doc, node, "note", "Note"),
        ],
        "dependency" => vec![
            umodel_attr(doc, node, "label", "Label"),
            umodel_block(doc, node, "note", "Note"),
        ],
        "realize" => vec![umodel_attr(doc, node, "label", "Label")],
        _ => Vec::new(),
    }
}

fn static_attr_name(name: &str) -> &'static str {
    match name {
        "evt" => "evt",
        "name" => "name",
        "type" => "type",
        "visibility" => "visibility",
        "modifiers" => "modifiers",
        "role" => "role",
        "label" => "label",
        _ => "",
    }
}

fn static_block_name(tag: &str) -> &'static str {
    match tag {
        "doc" => "doc",
        "note" => "note",
        "code" => "code",
        "entry" => "entry",
        "exit" => "exit",
        "action" => "action",
        "guard" => "guard",
        _ => "",
    }
}

pub struct ModelEditing;

impl ModelEditing {
    pub fn apply(
        format: ModelFormat,
        text: &str,
        spec: &ModelEditSpec,
    ) -> Result<String, ModelEditError> {
        match format {
            ModelFormat::QModel => apply_qmodel(text, spec),
            ModelFormat::UModel => apply_umodel(text, spec),
        }
    }

    pub fn apply_action(
        format: ModelFormat,
        text: &str,
        target_path: &[usize],
        action: ElementAction,
    ) -> Result<String, ModelEditError> {
        match format {
            ModelFormat::QModel => apply_qmodel_action(text, target_path, action),
            ModelFormat::UModel => Err(edit_error("structural qmodel action on umodel")),
        }
    }

    pub fn move_sibling(
        format: ModelFormat,
        text: &str,
        target_path: &[usize],
        delta: i32,
    ) -> Result<String, ModelEditError> {
        if delta == 0 {
            return Ok(text.to_string());
        }
        match format {
            ModelFormat::QModel => move_qmodel_sibling(text, target_path, delta),
            ModelFormat::UModel => Err(edit_error("structural qmodel move on umodel")),
        }
    }

    pub fn can_move_sibling(
        format: ModelFormat,
        text: &str,
        target_path: &[usize],
        delta: i32,
    ) -> bool {
        if delta == 0 {
            return false;
        }
        match format {
            ModelFormat::QModel => qxml::parse(text)
                .ok()
                .and_then(|doc| {
                    let node = q_node_at_path(&doc, target_path).ok()?;
                    qmodel_sibling_swap(&doc, node, delta).map(|_| ())
                })
                .is_some(),
            ModelFormat::UModel => false,
        }
    }

    pub fn rename_file_path(
        format: ModelFormat,
        text: &str,
        target_path: &[usize],
        new_path: &str,
    ) -> Result<String, ModelEditError> {
        match format {
            ModelFormat::QModel => rename_qmodel_file_path(text, target_path, new_path),
            ModelFormat::UModel => Err(edit_error("file rename is not supported for umodel")),
        }
    }

    /// Reparent a qmodel file/directory marker into `target_dir` (empty string
    /// means model root, non-empty directories end with `/`). A directory move
    /// also rewrites every file path under its old prefix.
    pub fn reparent_file_path(
        format: ModelFormat,
        text: &str,
        target_path: &[usize],
        target_dir: &str,
    ) -> Result<String, ModelEditError> {
        match format {
            ModelFormat::QModel => reparent_qmodel_file_path(text, target_path, target_dir),
            ModelFormat::UModel => Err(edit_error("file hierarchy move is not supported for umodel")),
        }
    }
}

fn normalize_attribute_value(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

fn normalize_block_lines(value: &str) -> Vec<String> {
    let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
    let normalized = normalized.strip_suffix('\n').unwrap_or(&normalized);
    normalized.split('\n').map(str::to_string).collect()
}

fn set_attribute(
    attrs: &mut Vec<(String, String)>,
    name: &str,
    value: &str,
) -> Result<(), ModelEditError> {
    if name.is_empty() {
        return Err(edit_error("unsupported editable attribute"));
    }
    let value = normalize_attribute_value(value);
    if value.is_empty() {
        attrs.retain(|(key, _)| key != name);
    } else if let Some((_, existing)) = attrs.iter_mut().find(|(key, _)| key == name) {
        *existing = value;
    } else {
        attrs.push((name.to_string(), value));
    }
    Ok(())
}

fn apply_qmodel(text: &str, spec: &ModelEditSpec) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let node = q_node_at_path(&doc, &spec.path)?;
    match spec.target {
        ModelEditKind::Attribute(name) => {
            set_attribute(&mut doc.nodes[node].attrs, name, &spec.value)?;
        }
        ModelEditKind::Params => {
            if doc.nodes[node].tag != "operation" {
                return Err(edit_error("params edit requires an operation"));
            }
            let params = parse_params(&spec.value)?;
            let old_children = std::mem::take(&mut doc.nodes[node].children);
            let mut new_children: Vec<usize> = old_children
                .into_iter()
                .filter(|&child| doc.nodes[child].tag != "param")
                .collect();
            for (name, ty) in params {
                let mut attrs = Vec::new();
                if !name.is_empty() {
                    attrs.push(("name".to_string(), name));
                }
                if !ty.is_empty() {
                    attrs.push(("type".to_string(), ty));
                }
                let child_idx = doc.nodes.len();
                doc.nodes
                    .push(new_q_node("param", attrs, Some(node), None, true));
                new_children.push(child_idx);
            }
            doc.nodes[node].children = new_children;
        }
        ModelEditKind::Block(tag) => {
            if tag.is_empty() {
                return Err(edit_error("unsupported editable block"));
            }
            let lines = normalize_block_lines(&spec.value);
            if lines.is_empty() || lines.iter().all(|line| line.trim().is_empty()) {
                let mut children = std::mem::take(&mut doc.nodes[node].children);
                children.retain(|&child| doc.nodes[child].tag != tag);
                doc.nodes[node].children = children;
            } else if let Some(child) = doc.nodes[node]
                .children
                .iter()
                .copied()
                .find(|&child| doc.nodes[child].tag == tag)
            {
                doc.nodes[child].lines = Some(lines);
                doc.nodes[child].self_closed = false;
            } else {
                let child_idx = doc.nodes.len();
                doc.nodes
                    .push(new_q_node(tag, Vec::new(), Some(node), Some(lines), false));
                doc.nodes[node].children.push(child_idx);
            }
        }
    }
    Ok(qxml::write(&doc))
}

fn apply_umodel(text: &str, spec: &ModelEditSpec) -> Result<String, ModelEditError> {
    let mut doc = uxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let node = u_node_at_path(&doc, &spec.path)?;
    match spec.target {
        ModelEditKind::Attribute(name) => {
            set_attribute(&mut doc.nodes[node].attrs, name, &spec.value)?;
        }
        ModelEditKind::Params => {
            return Err(edit_error("params edit is not supported for umodel"));
        }
        ModelEditKind::Block(tag) => {
            if tag.is_empty() {
                return Err(edit_error("unsupported editable block"));
            }
            let lines = normalize_block_lines(&spec.value);
            if lines.is_empty() || lines.iter().all(|line| line.trim().is_empty()) {
                let mut children = std::mem::take(&mut doc.nodes[node].children);
                children.retain(|&child| doc.nodes[child].tag != tag);
                doc.nodes[node].children = children;
            } else if let Some(child) = doc.nodes[node]
                .children
                .iter()
                .copied()
                .find(|&child| doc.nodes[child].tag == tag)
            {
                doc.nodes[child].lines = Some(lines);
                doc.nodes[child].self_closed = false;
            } else {
                let child_idx = doc.nodes.len();
                doc.nodes.push(uxml::Node {
                    tag: tag.to_string(),
                    attrs: Vec::new(),
                    children: Vec::new(),
                    parent: Some(node),
                    lines: Some(lines),
                    line: 0,
                    tag_end_line: 0,
                    end_line: 0,
                    self_closed: false,
                    plain_text: false,
                    cdata_count: 1,
                    cdata_line: 0,
                    cdata_end_line: 0,
                });
                doc.nodes[node].children.push(child_idx);
            }
        }
    }
    Ok(uxml::write(&doc))
}

fn q_node_at_path(doc: &qxml::Doc, path: &[usize]) -> Result<usize, ModelEditError> {
    let mut node = doc.root;
    for &pos in path {
        node = doc.nodes[node]
            .children
            .get(pos)
            .copied()
            .ok_or_else(|| edit_error("edit target path is invalid"))?;
    }
    Ok(node)
}

fn u_node_at_path(doc: &uxml::Doc, path: &[usize]) -> Result<usize, ModelEditError> {
    let mut node = doc.root;
    for &pos in path {
        node = doc.nodes[node]
            .children
            .get(pos)
            .copied()
            .ok_or_else(|| edit_error("edit target path is invalid"))?;
    }
    Ok(node)
}

fn new_q_node(
    tag: &str,
    attrs: Vec<(String, String)>,
    parent: Option<usize>,
    lines: Option<Vec<String>>,
    self_closed: bool,
) -> qxml::Node {
    qxml::Node {
        tag: tag.to_string(),
        attrs,
        children: Vec::new(),
        parent,
        lines,
        line: 0,
        tag_end_line: 0,
        end_line: 0,
        self_closed,
        plain_text: false,
        cdata_count: if self_closed { 0 } else { 1 },
        cdata_line: 0,
        cdata_end_line: 0,
    }
}

fn parse_params(value: &str) -> Result<Vec<(String, String)>, ModelEditError> {
    let value = normalize_attribute_value(value);
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for raw in value.split(',') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        let (name, ty) = if let Some((name, ty)) = item.split_once(':') {
            (name.trim(), ty.trim())
        } else {
            let mut parts = item.split_whitespace();
            let name = parts.next().unwrap_or("");
            let ty = parts.next().unwrap_or("");
            if parts.next().is_some() {
                return Err(edit_error(format!(
                    "invalid param \"{item}\": use name: type"
                )));
            }
            (name, ty)
        };
        if name.is_empty() {
            return Err(edit_error(format!("invalid param \"{item}\": empty name")));
        }
        out.push((name.to_string(), ty.to_string()));
    }
    Ok(out)
}

fn unique_q_child_name(doc: &qxml::Doc, parent: usize, tag: &str, base: &str) -> String {
    let used: Vec<&str> = qxml::kids(doc, parent, tag)
        .into_iter()
        .filter_map(|child| qxml::attr(doc, child, "name"))
        .collect();
    if !used.contains(&base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}{n}");
        if !used.contains(&candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

fn unique_q_file_path(doc: &qxml::Doc, parent: usize) -> String {
    let used: Vec<&str> = qxml::kids(doc, parent, "file")
        .into_iter()
        .filter_map(|child| qxml::attr(doc, child, "path"))
        .collect();
    let mut n = 1usize;
    loop {
        let candidate = if n == 1 {
            "new_file.rs".to_string()
        } else {
            format!("new_file_{n}.rs")
        };
        if !used.contains(&candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

fn unique_q_dir_path(doc: &qxml::Doc, parent: usize) -> String {
    let used: Vec<&str> = qxml::kids(doc, parent, "file")
        .into_iter()
        .filter_map(|child| qxml::attr(doc, child, "path"))
        .collect();
    let mut n = 1usize;
    loop {
        let candidate = if n == 1 {
            "new_dir/".to_string()
        } else {
            format!("new_dir_{n}/")
        };
        if !used.contains(&candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

fn validate_q_file_path(raw: &str) -> Result<String, ModelEditError> {
    let path = normalize_attribute_value(raw);
    if path.is_empty() {
        return Err(edit_error("file path is empty"));
    }
    if path.starts_with('/') || path.starts_with('\\') || path.contains('\\') {
        return Err(edit_error("file path must be relative and use /"));
    }
    if path
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return Err(edit_error("file path has invalid characters"));
    }
    let body = path.trim_end_matches('/');
    if body.is_empty() || body.split('/').any(str::is_empty) {
        return Err(edit_error("file path has invalid segments"));
    }
    Ok(path)
}

fn rename_qmodel_file_path(
    text: &str,
    target_path: &[usize],
    new_path: &str,
) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let target = q_node_at_path(&doc, target_path)?;
    if doc.nodes[target].tag != "file" {
        return Err(edit_error("rename requires a file or directory marker"));
    }
    let new_path = validate_q_file_path(new_path)?;
    if qxml::attr(&doc, target, "path") == Some(new_path.as_str()) {
        return Ok(text.to_string());
    }
    let duplicate = (0..doc.nodes.len()).any(|idx| {
        idx != target
            && doc.nodes[idx].tag == "file"
            && qxml::attr(&doc, idx, "path") == Some(new_path.as_str())
    });
    if duplicate {
        return Err(edit_error(format!("exists: {new_path}")));
    }
    set_attribute(&mut doc.nodes[target].attrs, "path", &new_path)?;
    Ok(qxml::write(&doc))
}

fn normalize_q_target_dir(raw: &str) -> Result<String, ModelEditError> {
    let target_dir = normalize_attribute_value(raw);
    if target_dir.is_empty() {
        return Ok(String::new());
    }
    if !target_dir.ends_with('/') {
        return Err(edit_error("target directory path must end with /"));
    }
    validate_q_file_path(&target_dir)
}

fn reparent_qmodel_file_path(
    text: &str,
    target_path: &[usize],
    target_dir: &str,
) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let source = q_node_at_path(&doc, target_path)?;
    if doc.nodes[source].tag != "file" {
        return Err(edit_error("reparent requires a file or directory marker"));
    }
    let old_path = qxml::attr(&doc, source, "path")
        .filter(|path| !path.is_empty())
        .ok_or_else(|| edit_error("file path is empty"))?
        .to_string();
    let target_dir = normalize_q_target_dir(target_dir)?;
    let is_dir = old_path.ends_with('/');

    let old_prefix;
    let new_prefix;
    if is_dir {
        old_prefix = old_path.clone();
        let trimmed = old_path.trim_end_matches('/');
        let name = trimmed
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| edit_error("directory path has no name"))?;
        new_prefix = format!("{target_dir}{name}/");
        if target_dir == old_prefix || target_dir.starts_with(&old_prefix) {
            return Err(edit_error("cannot move a directory into itself"));
        }
    } else {
        old_prefix = old_path.clone();
        let name = old_path
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| edit_error("file path has no name"))?;
        new_prefix = format!("{target_dir}{name}");
    }
    if new_prefix == old_prefix {
        return Ok(text.to_string());
    }
    if !target_dir.is_empty() {
        let target_exists = (0..doc.nodes.len()).any(|idx| {
            doc.nodes[idx].tag == "file"
                && qxml::attr(&doc, idx, "path")
                    .is_some_and(|path| path == target_dir || path.starts_with(&target_dir))
        });
        if !target_exists {
            return Err(edit_error(format!(
                "target directory does not exist: {}",
                target_dir.trim_end_matches('/')
            )));
        }
    }

    let mut plans: Vec<(usize, String)> = Vec::new();
    if is_dir {
        for idx in 0..doc.nodes.len() {
            if doc.nodes[idx].tag != "file" {
                continue;
            }
            let Some(path) = qxml::attr(&doc, idx, "path") else {
                continue;
            };
            if path == old_prefix || path.starts_with(&old_prefix) {
                let suffix = &path[old_prefix.len()..];
                plans.push((idx, format!("{new_prefix}{suffix}")));
            }
        }
    } else {
        plans.push((source, new_prefix));
    }
    if plans.is_empty() {
        return Err(edit_error("nothing to move"));
    }

    let affected: HashSet<usize> = plans.iter().map(|(idx, _)| *idx).collect();
    let unaffected: HashSet<&str> = (0..doc.nodes.len())
        .filter(|idx| !affected.contains(idx))
        .filter(|&idx| doc.nodes[idx].tag == "file")
        .filter_map(|idx| qxml::attr(&doc, idx, "path"))
        .collect();
    let mut planned = HashSet::new();
    for (_, new_path) in &plans {
        if unaffected.contains(new_path.as_str()) || !planned.insert(new_path.clone()) {
            return Err(edit_error(format!("exists: {new_path}")));
        }
    }
    for (idx, new_path) in plans {
        set_attribute(&mut doc.nodes[idx].attrs, "path", &new_path)?;
    }
    Ok(qxml::write(&doc))
}

fn unique_q_state_name(doc: &qxml::Doc, base: &str) -> String {
    let used: Vec<&str> = (0..doc.nodes.len())
        .filter(|&idx| doc.nodes[idx].tag == "state")
        .filter_map(|idx| qxml::attr(doc, idx, "name"))
        .collect();
    if !used.contains(&base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}{n}");
        if !used.contains(&candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

fn state_has_ancestor(doc: &qxml::Doc, parent: usize, candidate: usize, ancestor: usize) -> bool {
    let Some(ancestor_name) = qxml::attr(doc, ancestor, "name") else {
        return false;
    };
    let states = qxml::kids(doc, parent, "state");
    let mut cur = candidate;
    for _ in 0..1000 {
        let Some(super_name) = qxml::attr(doc, cur, "super") else {
            return false;
        };
        if super_name == ancestor_name {
            return true;
        }
        let Some(next) = states
            .iter()
            .copied()
            .find(|&state| qxml::attr(doc, state, "name") == Some(super_name))
        else {
            return false;
        };
        cur = next;
    }
    false
}

fn apply_qmodel_action(
    text: &str,
    target_path: &[usize],
    action: ElementAction,
) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let target = q_node_at_path(&doc, target_path)?;
    let target_tag = doc.nodes[target].tag.clone();
    match action {
        ElementAction::AddPackage => {
            if !matches!(target_tag.as_str(), "model" | "package") {
                return Err(edit_error(
                    "package can only be added under model or package",
                ));
            }
            let name = unique_q_child_name(&doc, target, "package", "NewPackage");
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "package",
                vec![("name".to_string(), name)],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddDirectory => {
            if target_tag != "model" {
                return Err(edit_error("directory can only be added under model"));
            }
            let path = unique_q_dir_path(&doc, target);
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "file",
                vec![("path".to_string(), path)],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddFile => {
            if target_tag != "model" {
                return Err(edit_error("file can only be added under model"));
            }
            let path = unique_q_file_path(&doc, target);
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "file",
                vec![("path".to_string(), path)],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::Delete => {
            if target_tag == "model" {
                return Err(edit_error("cannot delete model root"));
            }
            let parent = doc.nodes[target]
                .parent
                .ok_or_else(|| edit_error("target has no parent"))?;
            doc.nodes[parent].children.retain(|&child| child != target);
        }
        ElementAction::AddPeerState => {
            if target_tag != "state" {
                return Err(edit_error("peer state requires a state target"));
            }
            let parent = doc.nodes[target]
                .parent
                .ok_or_else(|| edit_error("state has no parent statechart"))?;
            if doc.nodes[parent].tag != "statechart" {
                return Err(edit_error("state parent must be a statechart"));
            }
            let name = unique_q_state_name(&doc, "NewState");
            let mut attrs = vec![("name".to_string(), name)];
            if let Some(super_name) = qxml::attr(&doc, target, "super") {
                attrs.push(("super".to_string(), super_name.to_string()));
            }
            let child = doc.nodes.len();
            doc.nodes
                .push(new_q_node("state", attrs, Some(parent), None, true));
            let children_len = doc.nodes[parent].children.len();
            let target_pos = doc.nodes[parent]
                .children
                .iter()
                .position(|&c| c == target)
                .ok_or_else(|| edit_error("state has no position in statechart"))?;
            let mut insert_pos = target_pos + 1;
            while insert_pos < children_len {
                let candidate = doc.nodes[parent].children[insert_pos];
                if doc.nodes[candidate].tag == "state"
                    && state_has_ancestor(&doc, parent, candidate, target)
                {
                    insert_pos += 1;
                } else {
                    break;
                }
            }
            doc.nodes[parent].children.insert(insert_pos, child);
        }
    }
    Ok(qxml::write(&doc))
}

fn qmodel_sibling_swap(doc: &qxml::Doc, node: usize, delta: i32) -> Option<(usize, usize, usize)> {
    let parent = doc.nodes[node].parent?;
    let tag = doc.nodes[node].tag.as_str();
    let positions: Vec<usize> = doc.nodes[parent]
        .children
        .iter()
        .enumerate()
        .filter(|&(_, &child)| doc.nodes[child].tag == tag)
        .map(|(pos, _)| pos)
        .collect();
    let current = positions
        .iter()
        .position(|&pos| doc.nodes[parent].children[pos] == node)?;
    let target = current as i32 + delta;
    if target < 0 || target as usize >= positions.len() {
        return None;
    }
    Some((parent, positions[current], positions[target as usize]))
}

fn move_qmodel_sibling(
    text: &str,
    target_path: &[usize],
    delta: i32,
) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let node = q_node_at_path(&doc, target_path)?;
    let Some((parent, from, to)) = qmodel_sibling_swap(&doc, node, delta) else {
        return Ok(text.to_string());
    };
    doc.nodes[parent].children.swap(from, to);
    Ok(qxml::write(&doc))
}

#[cfg(test)]
mod tests {
    use super::{
        ElementAction, ModelEditKind, ModelEditSpec, ModelEditing, editable_fields, path_for_node,
    };
    use crate::application::model_core::{ModelCore, ModelFormat};

    fn named_node_q(doc: &qmodel_core::xml::Doc, tag: &str, name: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| {
                doc.nodes[i].tag == tag && qmodel_core::xml::attr(doc, i, "name") == Some(name)
            })
            .unwrap()
    }

    fn named_node_q_file(doc: &qmodel_core::xml::Doc, path: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| {
                doc.nodes[i].tag == "file" && qmodel_core::xml::attr(doc, i, "path") == Some(path)
            })
            .unwrap()
    }

    fn named_node_q_tag(doc: &qmodel_core::xml::Doc, tag: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| doc.nodes[i].tag == tag)
            .unwrap()
    }

    fn named_node_u(doc: &umodel_core::xml::Doc, tag: &str, name: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| {
                doc.nodes[i].tag == tag && umodel_core::xml::attr(doc, i, "name") == Some(name)
            })
            .unwrap()
    }

    #[test]
    fn qmodel_attribute_and_block_edits_canonicalize_and_reparse() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle"/>
</statechart>
</class>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let attr = named_node_q(
            &match &parsed {
                crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
                _ => unreachable!(),
            },
            "attribute",
            "mode",
        );
        let path = path_for_node(&parsed, attr).unwrap();
        let edits = editable_fields(&parsed, attr);
        assert!(edits.iter().any(|edit| edit.label == "Type" && edit.target == ModelEditKind::Attribute("type")));

        let type_edit = ModelEditSpec {
            path: path.clone(),
            target: ModelEditKind::Attribute("type"),
            value: "u16".into(),
        };
        let edited = ModelEditing::apply(ModelFormat::QModel, text, &type_edit).unwrap();
        assert!(edited.contains("<attribute name=\"mode\" type=\"u16\"/>"));
        assert!(ModelCore::parse(ModelFormat::QModel, &edited).is_ok());

        let doc_edit = ModelEditSpec {
            path,
            target: ModelEditKind::Block("doc"),
            value: "Main mode.\nSecond line.".into(),
        };
        let with_doc = ModelEditing::apply(ModelFormat::QModel, &edited, &doc_edit).unwrap();
        assert!(with_doc.contains("<doc><![CDATA["));
        assert!(with_doc.contains("Main mode."));
        assert!(with_doc.contains("Second line."));

        let clear = ModelEditSpec {
            path: path_for_node(
                &ModelCore::parse(ModelFormat::QModel, &with_doc).unwrap(),
                named_node_q(
                    &match ModelCore::parse(ModelFormat::QModel, &with_doc).unwrap() {
                        crate::application::model_core::ParsedModel::QModel(doc) => doc,
                        _ => unreachable!(),
                    },
                    "attribute",
                    "mode",
                ),
            )
            .unwrap(),
            target: ModelEditKind::Block("doc"),
            value: String::new(),
        };
        let cleared = ModelEditing::apply(ModelFormat::QModel, &with_doc, &clear).unwrap();
        assert!(!cleared.contains("<doc>"));
    }

    #[test]
    fn umodel_role_label_and_note_edits_reparse() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <interface name="IContract" role="provides"/>
        <component name="Window"/>
    </package>
    <dependency from="App::Window" to="App::IContract" label="lends"/>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let interface = named_node_u(
            &match &parsed {
                crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
                _ => unreachable!(),
            },
            "interface",
            "IContract",
        );
        let path = path_for_node(&parsed, interface).unwrap();
        let edits = editable_fields(&parsed, interface);
        assert!(edits.iter().any(|edit| edit.label == "Role"));
        let role = ModelEditSpec {
            path: path.clone(),
            target: ModelEditKind::Attribute("role"),
            value: "requires".into(),
        };
        let edited = ModelEditing::apply(ModelFormat::UModel, text, &role).unwrap();
        assert!(edited.contains("<interface name=\"IContract\" role=\"requires\"/>"));
        let note = ModelEditSpec {
            path,
            target: ModelEditKind::Block("note"),
            value: "Contract description".into(),
        };
        let with_note = ModelEditing::apply(ModelFormat::UModel, &edited, &note).unwrap();
        assert!(with_note.contains("Contract description"));
        assert!(ModelCore::parse(ModelFormat::UModel, &with_note).is_ok());
    }

    #[test]
    fn qmodel_operation_params_edit_replaces_param_elements() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<operation name="update" type="void"/>
</class>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let operation = named_node_q(&doc, "operation", "update");
        let path = path_for_node(&parsed, operation).unwrap();
        let edits = editable_fields(&parsed, operation);
        let labels: Vec<_> = edits.iter().map(|edit| edit.label.as_str()).collect();
        assert!(labels.contains(&"Name"));
        assert!(labels.contains(&"Return type"));
        assert!(labels.contains(&"Params (name: type, ...)"));

        let spec = ModelEditSpec {
            path: path.clone(),
            target: ModelEditKind::Params,
            value: "mode: u8, count: u16".into(),
        };
        let edited = ModelEditing::apply(ModelFormat::QModel, text, &spec).unwrap();
        assert!(edited.contains("<param name=\"mode\" type=\"u8\"/>"));
        assert!(edited.contains("<param name=\"count\" type=\"u16\"/>"));
        assert!(ModelCore::parse(ModelFormat::QModel, &edited).is_ok());

        let reparsed = ModelCore::parse(ModelFormat::QModel, &edited).unwrap();
        let doc2 = match &reparsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let operation2 = named_node_q(&doc2, "operation", "update");
        let edits2 = editable_fields(&reparsed, operation2);
        let params = edits2
            .iter()
            .find(|edit| edit.target == ModelEditKind::Params)
            .unwrap();
        assert_eq!(params.value, "mode: u8, count: u16");

        let clear = ModelEditSpec {
            path: path_for_node(&reparsed, operation2).unwrap(),
            target: ModelEditKind::Params,
            value: String::new(),
        };
        let cleared = ModelEditing::apply(ModelFormat::QModel, &edited, &clear).unwrap();
        assert!(!cleared.contains("<param"));
    }

    #[test]
    fn qmodel_model_root_actions_add_package_file_and_peer_state_and_move() {
        let text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\" codegen=\"Rust\"/>\n";
        let added_package =
            ModelEditing::apply_action(ModelFormat::QModel, text, &[], ElementAction::AddPackage)
                .unwrap();
        assert!(added_package.contains("<package name=\"NewPackage\"/>"));
        let added_file = ModelEditing::apply_action(
            ModelFormat::QModel,
            &added_package,
            &[],
            ElementAction::AddFile,
        )
        .unwrap();
        assert!(added_file.contains("<file path=\"new_file.rs\"/>"));
        assert!(
            ModelCore::validate(ModelFormat::QModel, &added_file)
                .iter()
                .all(|diagnostic| diagnostic.severity
                    != crate::application::model_core::DiagnosticSeverity::Error)
        );

        let state_text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="top"/>
<state name="top"/>
<state name="child" super="top"/>
<state name="other"/>
</statechart>
</class>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, state_text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let child = named_node_q(&doc, "state", "child");
        let child_path = path_for_node(&parsed, child).unwrap();
        let with_peer = ModelEditing::apply_action(
            ModelFormat::QModel,
            state_text,
            &child_path,
            ElementAction::AddPeerState,
        )
        .unwrap();
        assert!(with_peer.contains("<state name=\"NewState\" super=\"top\"/>"));
        assert!(ModelCore::parse(ModelFormat::QModel, &with_peer).is_ok());

        let package_text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="First"/>
<package name="Second"/>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, package_text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let first = named_node_q(&doc, "package", "First");
        let first_path = path_for_node(&parsed, first).unwrap();
        assert!(ModelEditing::can_move_sibling(
            ModelFormat::QModel,
            package_text,
            &first_path,
            1
        ));
        assert!(!ModelEditing::can_move_sibling(
            ModelFormat::QModel,
            package_text,
            &first_path,
            -1
        ));
        let moved =
            ModelEditing::move_sibling(ModelFormat::QModel, package_text, &first_path, 1).unwrap();
        let first_pos = moved.find("name=\"First\"").unwrap();
        let second_pos = moved.find("name=\"Second\"").unwrap();
        assert!(second_pos < first_pos);
    }

    #[test]
    fn qmodel_directory_file_rename_and_delete_actions() {
        let text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\" codegen=\"Rust\"/>\n";
        let with_dir =
            ModelEditing::apply_action(ModelFormat::QModel, text, &[], ElementAction::AddDirectory)
                .unwrap();
        assert!(with_dir.contains("<file path=\"new_dir/\"/>"));
        let parsed = ModelCore::parse(ModelFormat::QModel, &with_dir).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let dir = named_node_q_file(&doc, "new_dir/");
        let dir_path = path_for_node(&parsed, dir).unwrap();
        let as_file =
            ModelEditing::rename_file_path(ModelFormat::QModel, &with_dir, &dir_path, "renamed.rs")
                .unwrap();
        assert!(as_file.contains("<file path=\"renamed.rs\"/>"));
        let parsed = ModelCore::parse(ModelFormat::QModel, &as_file).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let file = named_node_q_file(&doc, "renamed.rs");
        let file_path = path_for_node(&parsed, file).unwrap();
        let back_to_dir =
            ModelEditing::rename_file_path(ModelFormat::QModel, &as_file, &file_path, "renamed/")
                .unwrap();
        assert!(back_to_dir.contains("<file path=\"renamed/\"/>"));
        let deleted = ModelEditing::apply_action(
            ModelFormat::QModel,
            &back_to_dir,
            &file_path,
            ElementAction::Delete,
        )
        .unwrap();
        assert!(!deleted.contains("renamed"));
    }

    #[test]
    fn qmodel_file_and_directory_can_be_reparented() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<file path="docs/"/>
<file path="docs/sub/"/>
<file path="docs/sub/a.rs"/>
<file path="main.rs"/>
<file path="other/"/>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let main = named_node_q_file(&doc, "main.rs");
        let main_path = path_for_node(&parsed, main).unwrap();
        let moved_file =
            ModelEditing::reparent_file_path(ModelFormat::QModel, text, &main_path, "docs/")
                .unwrap();
        assert!(moved_file.contains("<file path=\"docs/main.rs\"/>"));
        assert!(!moved_file.contains("<file path=\"main.rs\"/>"));

        let parsed = ModelCore::parse(ModelFormat::QModel, &moved_file).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let sub = named_node_q_file(&doc, "docs/sub/");
        let sub_path = path_for_node(&parsed, sub).unwrap();
        let moved_dir =
            ModelEditing::reparent_file_path(ModelFormat::QModel, &moved_file, &sub_path, "other/")
                .unwrap();
        assert!(moved_dir.contains("<file path=\"other/sub/\"/>"));
        assert!(moved_dir.contains("<file path=\"other/sub/a.rs\"/>"));
        assert!(!moved_dir.contains("docs/sub/"));
        assert!(ModelCore::validate(ModelFormat::QModel, &moved_dir)
            .iter()
            .all(|d| d.severity != crate::application::model_core::DiagnosticSeverity::Error));

        let parsed = ModelCore::parse(ModelFormat::QModel, &moved_dir).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let dir = named_node_q_file(&doc, "other/sub/");
        let dir_path = path_for_node(&parsed, dir).unwrap();
        assert!(ModelEditing::reparent_file_path(
            ModelFormat::QModel,
            &moved_dir,
            &dir_path,
            "other/sub/"
        )
        .is_err());
    }

    #[test]
    fn qmodel_delete_removes_attribute_operation_statechart_and_initial() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
<operation name="run" type="void"/>
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle"/>
</statechart>
</class>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        for (tag, name) in [("attribute", "mode"), ("operation", "run")] {
            let node = named_node_q(&doc, tag, name);
            let path = path_for_node(&parsed, node).unwrap();
            let out =
                ModelEditing::apply_action(ModelFormat::QModel, text, &path, ElementAction::Delete)
                    .unwrap();
            assert!(!out.contains(&format!("name=\"{name}\"")));
        }
        let initial = named_node_q_tag(&doc, "initial");
        let initial_path = path_for_node(&parsed, initial).unwrap();
        let out = ModelEditing::apply_action(
            ModelFormat::QModel,
            text,
            &initial_path,
            ElementAction::Delete,
        )
        .unwrap();
        assert!(!out.contains("<initial"));
        let statechart = named_node_q_tag(&doc, "statechart");
        let statechart_path = path_for_node(&parsed, statechart).unwrap();
        let out = ModelEditing::apply_action(
            ModelFormat::QModel,
            text,
            &statechart_path,
            ElementAction::Delete,
        )
        .unwrap();
        assert!(!out.contains("<statechart"));
    }

    #[test]
    fn invalid_path_is_an_error() {
        let text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\"/>\n";
        let error = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: vec![99],
                target: ModelEditKind::Attribute("evt"),
                value: "Evt".into(),
            },
        )
        .unwrap_err();
        assert!(error.message.contains("path"));
    }
}
