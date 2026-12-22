//! Pure model editing backend: applies one field edit to model text and
//! returns canonical model text. No files, GPUI, or session state.

use std::fmt;

use qmodel_core::xml as qxml;
use umodel_core::xml as uxml;

use crate::application::model_core::{ModelFormat, ParsedModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEditKind {
    Attribute(&'static str),
    Block(&'static str),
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
            qmodel_attr(doc, node, "type", "Type"),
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
                doc.nodes.push(qxml::Node {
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
    Ok(qxml::write(&doc))
}

fn apply_umodel(text: &str, spec: &ModelEditSpec) -> Result<String, ModelEditError> {
    let mut doc = uxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let node = u_node_at_path(&doc, &spec.path)?;
    match spec.target {
        ModelEditKind::Attribute(name) => {
            set_attribute(&mut doc.nodes[node].attrs, name, &spec.value)?;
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

#[cfg(test)]
mod tests {
    use super::{ModelEditKind, ModelEditSpec, ModelEditing, editable_fields, path_for_node};
    use crate::application::model_core::{ModelCore, ModelFormat};

    fn named_node_q(doc: &qmodel_core::xml::Doc, tag: &str, name: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| {
                doc.nodes[i].tag == tag && qmodel_core::xml::attr(doc, i, "name") == Some(name)
            })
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
