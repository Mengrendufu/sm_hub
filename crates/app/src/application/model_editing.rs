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
    FileText,
    Params,
    Target,
    History,
    ElementKind,
    RelationKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectorEditControl {
    Text,
    Select(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementAction {
    AddPackage,
    AddDirectory,
    AddFile,
    AddClass,
    AddAttribute,
    AddOperation,
    AddStatechart,
    AddState,
    AddTransition,
    AddPeerState,
    AddSubsystem,
    AddComponent,
    AddInterface,
    AddDependency,
    AddRealize,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorEdit {
    pub label: String,
    pub target: ModelEditKind,
    pub value: String,
    pub multiline: bool,
    pub control: InspectorEditControl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelEditSpec {
    pub path: Vec<usize>,
    pub target: ModelEditKind,
    pub value: String,
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchInfo {
    pub target_internal: bool,
    pub has_choice: bool,
    pub has_else: bool,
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

/// Branch controls for a selected qmodel transition/choice/else node.
#[cfg(test)]
pub fn branch_info(parsed: &ParsedModel, node: usize) -> Option<BranchInfo> {
    let ParsedModel::QModel(doc) = parsed else {
        return None;
    };
    let n = doc.nodes.get(node)?;
    if !matches!(n.tag.as_str(), "tran" | "choice" | "else") {
        return None;
    }
    let target_internal = qxml::attr(doc, node, "target").is_none();
    let has_choice = n
        .children
        .iter()
        .any(|&child| doc.nodes[child].tag == "choice");
    let has_else = n
        .children
        .iter()
        .any(|&child| doc.nodes[child].tag == "else");
    Some(BranchInfo {
        target_internal,
        has_choice,
        has_else,
    })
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

/// Editable Inspector fields for the selected node.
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
        control: InspectorEditControl::Text,
    }
}

fn qmodel_visibility_edit(doc: &qxml::Doc, node: usize) -> InspectorEdit {
    let visibility = qxml::attr(doc, node, "visibility")
        .filter(|visibility| matches!(*visibility, "public" | "private"))
        .unwrap_or("public");
    qmodel_select(
        "Visibility",
        ModelEditKind::Attribute("visibility"),
        visibility.to_string(),
        vec!["public".to_string(), "private".to_string()],
    )
}

fn qmodel_receiver_edit(doc: &qxml::Doc, node: usize) -> InspectorEdit {
    let receiver = qxml::attr(doc, node, "receiver")
        .filter(|receiver| matches!(*receiver, "ref_mut" | "ref" | "value" | "none"))
        .unwrap_or("ref_mut");
    qmodel_select(
        "Receiver",
        ModelEditKind::Attribute("receiver"),
        receiver.to_string(),
        vec![
            "ref_mut".to_string(),
            "ref".to_string(),
            "value".to_string(),
            "none".to_string(),
        ],
    )
}

fn is_class_operation(doc: &qxml::Doc, node: usize) -> bool {
    doc.nodes[node].tag == "operation"
        && doc.nodes[node]
            .parent
            .is_some_and(|parent| doc.nodes[parent].tag == "class")
}

fn qmodel_block(doc: &qxml::Doc, node: usize, tag: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Block(static_block_name(tag)),
        value: qxml::block_text(doc, node, tag).unwrap_or_default(),
        multiline: true,
        control: InspectorEditControl::Text,
    }
}

fn qmodel_select(
    label: &str,
    target: ModelEditKind,
    value: String,
    options: Vec<String>,
) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target,
        value,
        multiline: false,
        control: InspectorEditControl::Select(options),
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
        control: InspectorEditControl::Text,
    }
}

fn qmodel_ancestor_statechart(doc: &qxml::Doc, node: usize) -> Option<usize> {
    let mut current = Some(node);
    while let Some(idx) = current {
        if doc.nodes[idx].tag == "statechart" {
            return Some(idx);
        }
        current = doc.nodes[idx].parent;
    }
    None
}

fn qmodel_owner_state(doc: &qxml::Doc, node: usize) -> Option<usize> {
    let mut current = doc.nodes[node].parent;
    while let Some(idx) = current {
        if doc.nodes[idx].tag == "state" {
            return Some(idx);
        }
        current = doc.nodes[idx].parent;
    }
    None
}

fn qmodel_state_names(doc: &qxml::Doc, statechart: usize) -> Vec<String> {
    qxml::kids(doc, statechart, "state")
        .into_iter()
        .filter_map(|state| qxml::attr(doc, state, "name").map(str::to_string))
        .collect()
}

fn qmodel_state_descendants(doc: &qxml::Doc, statechart: usize, root_state: usize) -> Vec<String> {
    let Some(root_name) = qxml::attr(doc, root_state, "name") else {
        return Vec::new();
    };
    let states = qxml::kids(doc, statechart, "state");
    let mut out = Vec::new();
    for state in states.iter().copied() {
        let Some(name) = qxml::attr(doc, state, "name") else {
            continue;
        };
        let mut current = qxml::attr(doc, state, "super").map(str::to_string);
        let mut seen = HashSet::new();
        for _ in 0..states.len() + 2 {
            let Some(parent) = current else {
                break;
            };
            if parent == root_name {
                out.push(name.to_string());
                break;
            }
            if !seen.insert(parent.clone()) {
                break;
            }
            current = states
                .iter()
                .copied()
                .find(|candidate| qxml::attr(doc, *candidate, "name") == Some(parent.as_str()))
                .and_then(|candidate| qxml::attr(doc, candidate, "super").map(str::to_string));
        }
    }
    out
}

fn qmodel_target_options(doc: &qxml::Doc, node: usize) -> Vec<String> {
    let Some(statechart) = qmodel_ancestor_statechart(doc, node) else {
        return Vec::new();
    };
    match doc.nodes[node].tag.as_str() {
        "tran" | "choice" | "else" => {
            let mut options = vec!["INTERNAL".to_string()];
            for state in qxml::kids(doc, statechart, "state") {
                let Some(name) = qxml::attr(doc, state, "name") else {
                    continue;
                };
                if !qxml::kids(doc, state, "history").is_empty() {
                    options.push(format!("{name} (via history)"));
                }
                options.push(name.to_string());
            }
            options
        }
        "initial" | "history" => match qmodel_owner_state(doc, node) {
            Some(owner) => qmodel_state_descendants(doc, statechart, owner),
            None => qmodel_state_names(doc, statechart),
        },
        _ => Vec::new(),
    }
}

fn qmodel_super_options(doc: &qxml::Doc, node: usize) -> Vec<String> {
    let Some(statechart) = qmodel_ancestor_statechart(doc, node) else {
        return vec!["(top-level)".to_string()];
    };
    let descendants = qmodel_state_descendants(doc, statechart, node);
    let mut options = vec!["(top-level)".to_string()];
    for state in qxml::kids(doc, statechart, "state") {
        if state == node {
            continue;
        }
        let Some(name) = qxml::attr(doc, state, "name") else {
            continue;
        };
        if !descendants.iter().any(|descendant| descendant == name) {
            options.push(name.to_string());
        }
    }
    options
}

fn qmodel_target_edit(doc: &qxml::Doc, node: usize, label: &str) -> InspectorEdit {
    let tag = doc.nodes[node].tag.as_str();
    let allow_internal = matches!(tag, "tran" | "choice" | "else");
    let target = qxml::attr(doc, node, "target");
    let via_history = qxml::attr(doc, node, "via") == Some("history");
    let value = match target {
        None if allow_internal => "INTERNAL".to_string(),
        None => String::new(),
        Some(target) if via_history && allow_internal => {
            format!("{target} (via history)")
        }
        Some(target) => target.to_string(),
    };
    qmodel_select(
        label,
        ModelEditKind::Target,
        value,
        qmodel_target_options(doc, node),
    )
}

fn qmodel_editable_fields(doc: &qxml::Doc, node: usize) -> Vec<InspectorEdit> {
    let Some(n) = doc.nodes.get(node) else {
        return Vec::new();
    };
    match n.tag.as_str() {
        "package" => vec![
            qmodel_attr(doc, node, "name", "Name"),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "class" => vec![
            qmodel_attr(doc, node, "name", "Name"),
            qmodel_visibility_edit(doc, node),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "statechart" => vec![
            qmodel_attr(doc, node, "evt", "Event type"),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "attribute" => vec![
            qmodel_attr(doc, node, "name", "Name"),
            qmodel_attr(doc, node, "type", "Type"),
            qmodel_visibility_edit(doc, node),
            qmodel_attr(doc, node, "modifiers", "Modifiers"),
            qmodel_block(doc, node, "doc", "Doc"),
        ],
        "operation" => {
            let mut edits = vec![
                qmodel_attr(doc, node, "name", "Name"),
                qmodel_attr(doc, node, "type", "Return type"),
                qmodel_params_edit(doc, node),
                qmodel_visibility_edit(doc, node),
            ];
            if is_class_operation(doc, node) {
                edits.push(qmodel_receiver_edit(doc, node));
            }
            edits.push(qmodel_attr(doc, node, "modifiers", "Modifiers"));
            edits.push(qmodel_block(doc, node, "code", "Code"));
            edits.push(qmodel_block(doc, node, "doc", "Doc"));
            edits
        }
        "state" => {
            let history = qxml::kids(doc, node, "history").into_iter().next();
            let history_edit = if let Some(history) = history {
                qmodel_select(
                    "History",
                    ModelEditKind::History,
                    qxml::attr(doc, history, "type")
                        .unwrap_or("shallow")
                        .to_string(),
                    vec!["shallow".to_string(), "deep".to_string()],
                )
            } else {
                qmodel_select(
                    "History",
                    ModelEditKind::History,
                    String::new(),
                    vec!["Add shallow".to_string(), "Add deep".to_string()],
                )
            };
            vec![
                qmodel_attr(doc, node, "name", "Name"),
                qmodel_select(
                    "Super",
                    ModelEditKind::Attribute("super"),
                    qxml::attr(doc, node, "super")
                        .unwrap_or("(top-level)")
                        .to_string(),
                    qmodel_super_options(doc, node),
                ),
                qmodel_block(doc, node, "prologue", "Prologue"),
                qmodel_block(doc, node, "entry", "Entry"),
                qmodel_block(doc, node, "exit", "Exit"),
                history_edit,
                qmodel_block(doc, node, "doc", "Doc"),
            ]
        }
        "initial" => vec![
            qmodel_target_edit(doc, node, "Target"),
            qmodel_block(doc, node, "action", "Action"),
        ],
        "history" => vec![
            qmodel_select(
                "History type",
                ModelEditKind::Attribute("type"),
                qxml::attr(doc, node, "type")
                    .unwrap_or("shallow")
                    .to_string(),
                vec!["shallow".to_string(), "deep".to_string()],
            ),
            qmodel_target_edit(doc, node, "Target"),
            qmodel_block(doc, node, "action", "Action"),
        ],
        "tran" => {
            let nested_branches = n
                .children
                .iter()
                .any(|&child| matches!(doc.nodes[child].tag.as_str(), "choice" | "else"));
            let mut edits = Vec::new();
            edits.push(qmodel_attr(doc, node, "trig", "Trigger"));
            if !nested_branches {
                edits.push(qmodel_target_edit(doc, node, "Target"));
            }
            edits.push(qmodel_block(doc, node, "action", "Action"));
            edits.push(qmodel_block(doc, node, "doc", "Doc"));
            edits
        }
        "choice" | "else" => {
            let nested_branches = n
                .children
                .iter()
                .any(|&child| matches!(doc.nodes[child].tag.as_str(), "choice" | "else"));
            let mut edits = Vec::new();
            if !nested_branches {
                edits.push(qmodel_target_edit(doc, node, "Target"));
            }
            if n.tag == "choice" {
                edits.push(qmodel_block(doc, node, "guard", "Guard"));
            }
            edits.push(qmodel_block(doc, node, "action", "Action"));
            edits
        }
        "file" => vec![qmodel_attr(doc, node, "path", "Path")],
        _ => Vec::new(),
    }
}

fn umodel_attr(doc: &uxml::Doc, node: usize, attr: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Attribute(static_attr_name(attr)),
        value: uxml::attr(doc, node, attr).unwrap_or("").to_string(),
        multiline: false,
        control: InspectorEditControl::Text,
    }
}

fn umodel_block(doc: &uxml::Doc, node: usize, tag: &str, label: &str) -> InspectorEdit {
    InspectorEdit {
        label: label.to_string(),
        target: ModelEditKind::Block(static_block_name(tag)),
        value: uxml::block_text(doc, node, tag).unwrap_or_default(),
        multiline: true,
        control: InspectorEditControl::Text,
    }
}

const UMODEL_CONVERTIBLE_KINDS: [&str; 3] = ["package", "subsystem", "component"];

fn umodel_relation_owner_allowed(owner: &str, relation: &str) -> bool {
    match relation {
        umodel_core::DEPENDENCY_TAG => {
            matches!(owner, "package" | "subsystem" | "component" | "interface")
        }
        umodel_core::REALIZE_TAG => matches!(owner, "subsystem" | "component"),
        _ => false,
    }
}

fn umodel_relation_target_allowed(relation: &str, target: &str) -> bool {
    match relation {
        umodel_core::DEPENDENCY_TAG => {
            matches!(target, "component" | "interface" | "subsystem")
        }
        umodel_core::REALIZE_TAG => target == "interface",
        _ => false,
    }
}

fn umodel_allows_child(parent: &str, child: &str) -> bool {
    match parent {
        "umodel" => matches!(child, "package" | "subsystem" | "component" | "interface"),
        "package" => {
            matches!(
                child,
                "package" | "subsystem" | "component" | "interface" | "note"
            ) || umodel_relation_owner_allowed(parent, child)
        }
        "subsystem" => {
            matches!(child, "subsystem" | "component" | "interface" | "note")
                || umodel_relation_owner_allowed(parent, child)
        }
        "component" => {
            matches!(child, "component" | "interface" | "note")
                || umodel_relation_owner_allowed(parent, child)
        }
        "interface" => {
            matches!(child, "note" | "attribute" | "operation")
                || umodel_relation_owner_allowed(parent, child)
        }
        "attribute" => child == "note",
        "operation" => matches!(child, "note" | "code"),
        "dependency" | "realize" => child == "note",
        _ => false,
    }
}

fn umodel_qualified_name(doc: &uxml::Doc, node: usize) -> Option<String> {
    let mut segments = Vec::new();
    let mut current = Some(node);
    while let Some(idx) = current {
        let n = &doc.nodes[idx];
        if n.tag == "umodel" {
            break;
        }
        if umodel_core::is_named(&n.tag) {
            if let Some(name) = uxml::attr(doc, idx, "name").filter(|name| !name.is_empty()) {
                segments.push(name);
            }
        }
        current = n.parent;
    }
    segments.reverse();
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("::"))
    }
}

fn umodel_is_relation_target(doc: &uxml::Doc, node: usize) -> bool {
    let Some(short_name) = uxml::attr(doc, node, "name").filter(|name| !name.is_empty()) else {
        return false;
    };
    let qualified_name = umodel_qualified_name(doc, node);
    doc.nodes.iter().enumerate().any(|(idx, n)| {
        umodel_core::is_relation(&n.tag)
            && uxml::attr(doc, idx, "to")
                .map(str::trim)
                .is_some_and(|to| {
                    to == short_name || qualified_name.as_deref() == Some(to)
                })
    })
}

fn umodel_kind_conversion_error(
    doc: &uxml::Doc,
    node: usize,
    target: &str,
) -> Option<String> {
    let n = doc.nodes.get(node)?;
    let current = n.tag.as_str();
    if !UMODEL_CONVERTIBLE_KINDS.contains(&current) {
        return Some(format!(
            "element kind edit requires package, subsystem, or component (got {current})"
        ));
    }
    if !UMODEL_CONVERTIBLE_KINDS.contains(&target) {
        return Some(format!(
            "element kind must be package, subsystem, or component (got {target})"
        ));
    }
    if target == current {
        return None;
    }
    match n.parent {
        Some(parent) if umodel_allows_child(&doc.nodes[parent].tag, target) => {}
        Some(parent) => {
            return Some(format!(
                "{target} is not allowed inside {}",
                doc.nodes[parent].tag
            ));
        }
        None => return Some(format!("{target} requires a container parent")),
    }
    for &child in &n.children {
        let child_tag = doc.nodes[child].tag.as_str();
        if !umodel_allows_child(target, child_tag) {
            return Some(format!(
                "{current} cannot become {target}: child {child_tag} is not allowed inside {target}"
            ));
        }
    }
    if target == "package" && umodel_is_relation_target(doc, node) {
        return Some(format!(
            "{current} cannot become package: element is a dependency/realize target"
        ));
    }
    None
}

fn umodel_kind_edit(doc: &uxml::Doc, node: usize) -> InspectorEdit {
    let current = doc.nodes[node].tag.clone();
    let options = UMODEL_CONVERTIBLE_KINDS
        .iter()
        .copied()
        .filter(|target| umodel_kind_conversion_error(doc, node, target).is_none())
        .map(str::to_string)
        .collect();
    InspectorEdit {
        label: "Kind".to_string(),
        target: ModelEditKind::ElementKind,
        value: current,
        multiline: false,
        control: InspectorEditControl::Select(options),
    }
}

fn umodel_relation_kind_edit(doc: &uxml::Doc, node: usize) -> InspectorEdit {
    let current = doc.nodes[node].tag.clone();
    let options = [umodel_core::DEPENDENCY_TAG, umodel_core::REALIZE_TAG]
        .iter()
        .copied()
        .filter(|target| umodel_relation_kind_conversion_error(doc, node, target).is_none())
        .map(str::to_string)
        .collect();
    InspectorEdit {
        label: "Kind".to_string(),
        target: ModelEditKind::RelationKind,
        value: current,
        multiline: false,
        control: InspectorEditControl::Select(options),
    }
}

fn umodel_relation_kind_conversion_error(
    doc: &uxml::Doc,
    node: usize,
    target: &str,
) -> Option<String> {
    let current = doc.nodes.get(node)?.tag.as_str();
    if !umodel_core::is_relation(current) {
        return Some(format!(
            "relation kind edit requires dependency or realize (got {current})"
        ));
    }
    if !matches!(
        target,
        umodel_core::DEPENDENCY_TAG | umodel_core::REALIZE_TAG
    ) {
        return Some(format!(
            "relation kind must be dependency or realize (got {target})"
        ));
    }
    if target == current {
        return None;
    }
    let owner = doc.nodes[node].parent;
    let Some(owner_tag) = owner.map(|parent| doc.nodes[parent].tag.as_str()) else {
        return Some(format!("{target} requires an owner element"));
    };
    if !umodel_relation_owner_allowed(owner_tag, target) {
        return Some(format!("{target} is not allowed inside {owner_tag}"));
    }
    if let Some(raw) = uxml::attr(doc, node, "to") {
        if raw.trim().is_empty() {
            return Some(format!(
                "cannot convert relation to {target}: empty to is invalid"
            ));
        }
        if let Some(message) = umodel_relation_target_error_for(doc, node, target, raw) {
            return Some(message);
        }
    }
    None
}

const UMODEL_UNASSIGNED_TARGET: &str = "(none)";

fn umodel_legal_relation_targets(
    doc: &uxml::Doc,
    owner: Option<usize>,
    relation: &str,
) -> Vec<(usize, String)> {
    if !umodel_core::is_relation(relation) {
        return Vec::new();
    }
    (0..doc.nodes.len())
        .filter(|&idx| Some(idx) != owner)
        .filter_map(|idx| {
            let tag = doc.nodes[idx].tag.as_str();
            if !umodel_relation_target_allowed(relation, tag) {
                return None;
            }
            let name = uxml::attr(doc, idx, "name")?;
            if name.is_empty() {
                return None;
            }
            umodel_qualified_name(doc, idx).map(|qualified| (idx, qualified))
        })
        .collect()
}

fn umodel_relation_target_error_for(
    doc: &uxml::Doc,
    node: usize,
    relation: &str,
    raw: &str,
) -> Option<String> {
    let raw = raw.trim();
    let owner = doc.nodes[node].parent;
    let targets = umodel_legal_relation_targets(doc, owner, relation);
    if targets.iter().any(|(_, qualified)| qualified == raw) {
        return None;
    }
    if !raw.contains("::") {
        let matches = targets
            .iter()
            .filter(|(_, qualified)| qualified.rsplit("::").next() == Some(raw))
            .count();
        if matches == 1 {
            return None;
        }
        if matches > 1 {
            return Some(format!(
                "ambiguous relation target {raw} (use qualified path)"
            ));
        }
    }
    let expected = if relation == umodel_core::REALIZE_TAG {
        "an interface other than the owner"
    } else {
        "a component, interface, or subsystem other than the owner"
    };
    Some(format!(
        "{raw} is not a valid {relation} target (must be {expected})"
    ))
}

fn umodel_relation_target_error(
    doc: &uxml::Doc,
    node: usize,
    raw: &str,
) -> Option<String> {
    let relation = doc.nodes.get(node)?.tag.as_str();
    umodel_relation_target_error_for(doc, node, relation, raw)
}

fn umodel_relation_target_edit(doc: &uxml::Doc, node: usize) -> InspectorEdit {
    let owner = doc.nodes[node].parent;
    let relation = doc.nodes[node].tag.as_str();
    let targets = umodel_legal_relation_targets(doc, owner, relation);
    let current = uxml::attr(doc, node, "to")
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let value = match current {
        None => UMODEL_UNASSIGNED_TARGET.to_string(),
        Some(raw) if targets.iter().any(|(_, qualified)| qualified == raw) => raw.to_string(),
        Some(raw) if !raw.contains("::") => {
            let matches: Vec<&str> = targets
                .iter()
                .filter(|(_, qualified)| qualified.rsplit("::").next() == Some(raw))
                .map(|(_, qualified)| qualified.as_str())
                .collect();
            if matches.len() == 1 {
                matches[0].to_string()
            } else {
                raw.to_string()
            }
        }
        Some(raw) => raw.to_string(),
    };
    let mut options = vec![UMODEL_UNASSIGNED_TARGET.to_string()];
    options.extend(targets.into_iter().map(|(_, qualified)| qualified));
    InspectorEdit {
        label: "Target".to_string(),
        target: ModelEditKind::Attribute("to"),
        value,
        multiline: false,
        control: InspectorEditControl::Select(options),
    }
}

fn umodel_interface_role_edit(doc: &uxml::Doc, node: usize) -> InspectorEdit {
    let role = uxml::attr(doc, node, "role")
        .filter(|role| matches!(*role, "provides" | "requires"))
        .unwrap_or("provides");
    InspectorEdit {
        label: "Role".to_string(),
        target: ModelEditKind::Attribute("role"),
        value: role.to_string(),
        multiline: false,
        control: InspectorEditControl::Select(vec!["provides".into(), "requires".into()]),
    }
}

fn umodel_editable_fields(doc: &uxml::Doc, node: usize) -> Vec<InspectorEdit> {
    let Some(n) = doc.nodes.get(node) else {
        return Vec::new();
    };
    match n.tag.as_str() {
        "package" | "subsystem" | "component" => vec![
            umodel_attr(doc, node, "name", "Name"),
            umodel_kind_edit(doc, node),
            umodel_block(doc, node, "note", "Note"),
        ],
        "interface" => vec![
            umodel_attr(doc, node, "name", "Name"),
            umodel_interface_role_edit(doc, node),
            umodel_block(doc, node, "note", "Note"),
        ],
        "attribute" | "operation" => vec![
            umodel_attr(doc, node, "name", "Name"),
            umodel_attr(doc, node, "type", "Type"),
            umodel_block(doc, node, "note", "Note"),
        ],
        "dependency" | "realize" => vec![
            umodel_relation_kind_edit(doc, node),
            umodel_relation_target_edit(doc, node),
            umodel_attr(doc, node, "label", "Label"),
            umodel_block(doc, node, "note", "Note"),
        ],
        _ => Vec::new(),
    }
}

fn static_attr_name(name: &str) -> &'static str {
    match name {
        "evt" => "evt",
        "name" => "name",
        "type" => "type",
        "visibility" => "visibility",
        "receiver" => "receiver",
        "modifiers" => "modifiers",
        "role" => "role",
        "label" => "label",
        "to" => "to",
        "super" => "super",
        "trig" => "trig",
        "path" => "path",
        _ => "",
    }
}

fn static_block_name(tag: &str) -> &'static str {
    match tag {
        "doc" => "doc",
        "note" => "note",
        "code" => "code",
        "prologue" => "prologue",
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
            ModelFormat::UModel => apply_umodel_action(text, target_path, action),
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
            ModelFormat::UModel => move_umodel_sibling(text, target_path, delta),
        }
    }

    /// Append an empty `choice` branch (`guard = Some("")`, edited later in
    /// Inspector) or terminal `else` branch (`guard = None`) to an internal
    /// transition or branch node.
    pub fn add_branch(
        format: ModelFormat,
        text: &str,
        target_path: &[usize],
        guard: Option<&str>,
    ) -> Result<String, ModelEditError> {
        match format {
            ModelFormat::QModel => add_qmodel_branch(text, target_path, guard),
            ModelFormat::UModel => Err(edit_error("choice branches are only supported for qmodel")),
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
            ModelFormat::UModel => uxml::parse(text)
                .ok()
                .and_then(|doc| {
                    let node = u_node_at_path(&doc, target_path).ok()?;
                    umodel_sibling_swap(&doc, node, delta).map(|_| ())
                })
                .is_some(),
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
            ModelFormat::UModel => Err(edit_error(
                "file hierarchy move is not supported for umodel",
            )),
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

fn apply_qmodel_block(doc: &mut qxml::Doc, node: usize, tag: &str, value: &str) {
    let lines = normalize_block_lines(value);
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
            if name == "path" && doc.nodes[node].tag == "file" {
                if !rename_qmodel_file_path_doc(&mut doc, node, &spec.value)? {
                    return Ok(text.to_string());
                }
            } else if name == "receiver" {
                if !is_class_operation(&doc, node) {
                    return Err(edit_error("receiver edit requires a class operation"));
                }
                let receiver = normalize_attribute_value(&spec.value);
                if !matches!(receiver.as_str(), "ref_mut" | "ref" | "value" | "none") {
                    return Err(edit_error(
                        "receiver must be ref_mut, ref, value, or none",
                    ));
                }
                set_attribute(&mut doc.nodes[node].attrs, "receiver", &receiver)?;
            } else {
                let value = if name == "super" && spec.value.trim() == "(top-level)" {
                    ""
                } else {
                    spec.value.as_str()
                };
                if name == "modifiers" && is_class_operation(&doc, node) {
                    if let Some(word) = value
                        .split_whitespace()
                        .find(|word| matches!(*word, "const" | "static" | "move"))
                    {
                        return Err(edit_error(format!(
                            "modifier `{word}` is not supported on class operation; use receiver attribute (`ref_mut`, `ref`, `value`, or `none`)"
                        )));
                    }
                }
                set_attribute(&mut doc.nodes[node].attrs, name, value)?;
            }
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
            apply_qmodel_block(&mut doc, node, tag, &spec.value);
        }
        ModelEditKind::FileText => {
            if doc.nodes[node].tag != "file" {
                return Err(edit_error("file text edit requires a file element"));
            }
            apply_qmodel_block(&mut doc, node, "text", &spec.value);
        }
        ModelEditKind::Target => {
            let tag = doc.nodes[node].tag.as_str();
            if !matches!(tag, "initial" | "history" | "tran" | "choice" | "else") {
                return Err(edit_error("target edit requires a target-bearing element"));
            }
            let allow_internal = matches!(tag, "tran" | "choice" | "else");
            let raw = normalize_attribute_value(&spec.value);
            if raw.is_empty() || raw == "INTERNAL" || raw == "(internal)" {
                if !allow_internal {
                    return Err(edit_error(
                        "internal target is only valid for transitions and branches",
                    ));
                }
                set_attribute(&mut doc.nodes[node].attrs, "target", "")?;
                set_attribute(&mut doc.nodes[node].attrs, "via", "")?;
            } else {
                let (target, via_history) = if let Some(target) = raw.strip_suffix(" (via history)")
                {
                    if !allow_internal {
                        return Err(edit_error(
                            "via history is only valid for transitions and branches",
                        ));
                    }
                    (target.trim(), true)
                } else {
                    (raw.as_str(), false)
                };
                if target.is_empty() {
                    return Err(edit_error("target cannot be empty"));
                }
                set_attribute(&mut doc.nodes[node].attrs, "target", target)?;
                if allow_internal {
                    set_attribute(
                        &mut doc.nodes[node].attrs,
                        "via",
                        if via_history { "history" } else { "" },
                    )?;
                } else if via_history {
                    return Err(edit_error(
                        "via history is only valid for transitions and branches",
                    ));
                }
            }
        }
        ModelEditKind::History => {
            if doc.nodes[node].tag != "state" {
                return Err(edit_error("history edit requires a state"));
            }
            let raw = normalize_attribute_value(&spec.value);
            let history_type = match raw.as_str() {
                "Add shallow" | "shallow" => "shallow",
                "Add deep" | "deep" => "deep",
                "" => return Err(edit_error("history type must be shallow or deep")),
                other => return Err(edit_error(format!("history type: {other}"))),
            };
            if let Some(history) = qxml::kids(&doc, node, "history").into_iter().next() {
                set_attribute(&mut doc.nodes[history].attrs, "type", history_type)?;
            } else {
                let state_name = qxml::attr(&doc, node, "name").unwrap_or("").to_string();
                let statechart = qmodel_ancestor_statechart(&doc, node)
                    .ok_or_else(|| edit_error("state is not in a statechart"))?;
                let has_substates = qxml::kids(&doc, statechart, "state")
                    .into_iter()
                    .any(|state| qxml::attr(&doc, state, "super") == Some(state_name.as_str()));
                if !has_substates {
                    return Err(edit_error(format!(
                        "{state_name} has no substates: only a composite state has a history"
                    )));
                }
                let default_target = qxml::kids(&doc, node, "initial")
                    .into_iter()
                    .next()
                    .and_then(|initial| qxml::attr(&doc, initial, "target"))
                    .filter(|target| !target.is_empty())
                    .map(str::to_string)
                    .ok_or_else(|| {
                        edit_error(format!(
                            "{state_name} needs an initial transition first (it gives the default target)"
                        ))
                    })?;
                let child = doc.nodes.len();
                doc.nodes.push(new_q_node(
                    "history",
                    vec![
                        ("type".to_string(), history_type.to_string()),
                        ("target".to_string(), default_target),
                    ],
                    Some(node),
                    None,
                    true,
                ));
                doc.nodes[node].children.push(child);
            }
        }
        ModelEditKind::ElementKind => {
            return Err(edit_error("element kind edit is not supported for qmodel"));
        }
        ModelEditKind::RelationKind => {
            return Err(edit_error("relation kind edit is not supported for qmodel"));
        }
    }
    Ok(qxml::write(&doc))
}

fn apply_umodel(text: &str, spec: &ModelEditSpec) -> Result<String, ModelEditError> {
    let mut doc = uxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let node = u_node_at_path(&doc, &spec.path)?;
    match spec.target {
        ModelEditKind::Attribute(name) => {
            if name == "to" {
                if !umodel_core::is_relation(&doc.nodes[node].tag) {
                    return Err(edit_error("target edit requires a dependency or realize relation"));
                }
                let raw = normalize_attribute_value(&spec.value);
                if raw.is_empty() || raw == UMODEL_UNASSIGNED_TARGET {
                    set_attribute(&mut doc.nodes[node].attrs, "to", "")?;
                } else {
                    if let Some(message) = umodel_relation_target_error(&doc, node, &raw) {
                        return Err(edit_error(message));
                    }
                    set_attribute(&mut doc.nodes[node].attrs, "to", &raw)?;
                }
            } else if name == "role" {
                if doc.nodes[node].tag != "interface" {
                    return Err(edit_error("role edit requires an interface"));
                }
                let raw = normalize_attribute_value(&spec.value);
                if !matches!(raw.as_str(), "provides" | "requires") {
                    return Err(edit_error("interface role must be provides or requires"));
                }
                set_attribute(&mut doc.nodes[node].attrs, "role", &raw)?;
            } else {
                set_attribute(&mut doc.nodes[node].attrs, name, &spec.value)?;
            }
        }
        ModelEditKind::Params => {
            return Err(edit_error("params edit is not supported for umodel"));
        }
        ModelEditKind::Target => {
            return Err(edit_error("target edit is not supported for umodel"));
        }
        ModelEditKind::History => {
            return Err(edit_error("history edit is not supported for umodel"));
        }
        ModelEditKind::FileText => {
            return Err(edit_error("file text edit is not supported for umodel"));
        }
        ModelEditKind::ElementKind => {
            let target = spec.value.trim();
            if let Some(message) = umodel_kind_conversion_error(&doc, node, target) {
                return Err(edit_error(message));
            }
            if doc.nodes[node].tag != target {
                doc.nodes[node].tag = target.to_string();
            }
        }
        ModelEditKind::RelationKind => {
            let target = spec.value.trim();
            if let Some(message) = umodel_relation_kind_conversion_error(&doc, node, target) {
                return Err(edit_error(message));
            }
            if doc.nodes[node].tag != target {
                doc.nodes[node].tag = target.to_string();
            }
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

fn new_u_node(
    tag: &str,
    attrs: Vec<(String, String)>,
    parent: Option<usize>,
    self_closed: bool,
) -> uxml::Node {
    uxml::Node {
        tag: tag.to_string(),
        attrs,
        children: Vec::new(),
        parent,
        lines: None,
        line: 0,
        tag_end_line: 0,
        end_line: 0,
        self_closed,
        plain_text: false,
        cdata_count: 0,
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

fn unique_u_child_name(
    doc: &uxml::Doc,
    parent: usize,
    tag: &str,
    base: &str,
) -> String {
    let used: Vec<&str> = uxml::kids(doc, parent, tag)
        .into_iter()
        .filter_map(|child| uxml::attr(doc, child, "name"))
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

fn rename_qmodel_file_path_doc(
    doc: &mut qxml::Doc,
    target: usize,
    new_path: &str,
) -> Result<bool, ModelEditError> {
    if doc.nodes[target].tag != "file" {
        return Err(edit_error("rename requires a file or directory marker"));
    }
    let new_path = validate_q_file_path(new_path)?;
    if qxml::attr(doc, target, "path") == Some(new_path.as_str()) {
        return Ok(false);
    }
    let duplicate = (0..doc.nodes.len()).any(|idx| {
        idx != target
            && doc.nodes[idx].tag == "file"
            && qxml::attr(doc, idx, "path") == Some(new_path.as_str())
    });
    if duplicate {
        return Err(edit_error(format!("exists: {new_path}")));
    }
    set_attribute(&mut doc.nodes[target].attrs, "path", &new_path)?;
    Ok(true)
}

fn rename_qmodel_file_path(
    text: &str,
    target_path: &[usize],
    new_path: &str,
) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let target = q_node_at_path(&doc, target_path)?;
    if !rename_qmodel_file_path_doc(&mut doc, target, new_path)? {
        return Ok(text.to_string());
    }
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
        ElementAction::AddClass => {
            if target_tag != "package" {
                return Err(edit_error("class can only be added under package"));
            }
            let name = unique_q_child_name(&doc, target, "class", "NewClass");
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "class",
                vec![("name".to_string(), name)],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddAttribute => {
            if !matches!(target_tag.as_str(), "package" | "class") {
                return Err(edit_error(
                    "attribute can only be added under package or class",
                ));
            }
            let name = unique_q_child_name(&doc, target, "attribute", "NewAttribute");
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "attribute",
                vec![
                    ("name".to_string(), name),
                    ("type".to_string(), "uint8_t".to_string()),
                ],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddOperation => {
            if !matches!(target_tag.as_str(), "package" | "class") {
                return Err(edit_error(
                    "operation can only be added under package or class",
                ));
            }
            let name = unique_q_child_name(&doc, target, "operation", "NewOperation");
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "operation",
                vec![
                    ("name".to_string(), name),
                    ("type".to_string(), "void".to_string()),
                ],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddStatechart => {
            if target_tag != "class" {
                return Err(edit_error("statechart can only be added under class"));
            }
            if !qxml::kids(&doc, target, "statechart").is_empty() {
                return Err(edit_error("class already has a statechart"));
            }
            let state_name = unique_q_state_name(&doc, "NewState");
            let statechart = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "statechart",
                vec![("evt".to_string(), "NewEvent".to_string())],
                Some(target),
                None,
                false,
            ));
            let initial = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "initial",
                vec![("target".to_string(), state_name.clone())],
                Some(statechart),
                None,
                true,
            ));
            let state = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "state",
                vec![("name".to_string(), state_name)],
                Some(statechart),
                None,
                true,
            ));
            doc.nodes[statechart].children = vec![initial, state];
            doc.nodes[target].children.push(statechart);
        }
        ElementAction::AddState => {
            if target_tag != "state" {
                return Err(edit_error("state can only be added under a state"));
            }
            let target_name = qxml::attr(&doc, target, "name")
                .filter(|name| !name.is_empty())
                .ok_or_else(|| edit_error("target state has no name"))?
                .to_string();
            let parent = doc.nodes[target]
                .parent
                .ok_or_else(|| edit_error("state has no parent statechart"))?;
            if doc.nodes[parent].tag != "statechart" {
                return Err(edit_error("state parent must be a statechart"));
            }
            let name = unique_q_state_name(&doc, "NewState");
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "state",
                vec![
                    ("name".to_string(), name),
                    ("super".to_string(), target_name),
                ],
                Some(parent),
                None,
                true,
            ));
            let target_pos = doc.nodes[parent]
                .children
                .iter()
                .position(|&c| c == target)
                .ok_or_else(|| edit_error("state has no position in statechart"))?;
            doc.nodes[parent].children.insert(target_pos + 1, child);
        }
        ElementAction::AddTransition => {
            if target_tag != "state" {
                return Err(edit_error("transition can only be added under a state"));
            }
            let mut used: HashSet<String> = HashSet::new();
            for tran in qxml::kids(&doc, target, "tran") {
                if let Some(trig) = qxml::attr(&doc, tran, "trig") {
                    for sig in qxml::trig_list(trig) {
                        let sig = sig.trim();
                        if !sig.is_empty() {
                            used.insert(sig.to_string());
                        }
                    }
                }
            }
            let mut trig = "NewEvent".to_string();
            let mut n = 2usize;
            while used.contains(&trig) {
                trig = format!("NewEvent{n}");
                n += 1;
            }
            let child = doc.nodes.len();
            doc.nodes.push(new_q_node(
                "tran",
                vec![("trig".to_string(), trig)],
                Some(target),
                None,
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddSubsystem => {
            return Err(edit_error("subsystem can only be added to umodel"));
        }
        ElementAction::AddComponent => {
            return Err(edit_error("component can only be added to umodel"));
        }
        ElementAction::AddInterface => {
            return Err(edit_error("interface can only be added to umodel"));
        }
        ElementAction::AddDependency => {
            return Err(edit_error("dependency can only be added to umodel"));
        }
        ElementAction::AddRealize => {
            return Err(edit_error("realize can only be added to umodel"));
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

fn append_umodel_relation(
    doc: &mut uxml::Doc,
    target: usize,
    relation_tag: &str,
) -> Result<(), ModelEditError> {
    let owner_tag = doc.nodes[target].tag.clone();
    if !umodel_relation_owner_allowed(&owner_tag, relation_tag) {
        let message = match relation_tag {
            umodel_core::DEPENDENCY_TAG => {
                "dependency can only be added under package, subsystem, component, or interface"
            }
            umodel_core::REALIZE_TAG => {
                "realize can only be added under subsystem or component"
            }
            _ => "unsupported relation kind",
        };
        return Err(edit_error(message));
    }
    let child = doc.nodes.len();
    doc.nodes
        .push(new_u_node(relation_tag, Vec::new(), Some(target), true));
    doc.nodes[target].children.push(child);
    Ok(())
}

fn apply_umodel_action(
    text: &str,
    target_path: &[usize],
    action: ElementAction,
) -> Result<String, ModelEditError> {
    let mut doc = uxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let target = u_node_at_path(&doc, target_path)?;
    let target_tag = doc.nodes[target].tag.clone();
    match action {
        ElementAction::AddPackage => {
            if target_tag != "package" {
                return Err(edit_error("package can only be added under package"));
            }
            let name = unique_u_child_name(&doc, target, "package", "NewPackage");
            let child = doc.nodes.len();
            doc.nodes.push(new_u_node(
                "package",
                vec![("name".to_string(), name)],
                Some(target),
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddSubsystem => {
            if !matches!(target_tag.as_str(), "package" | "subsystem") {
                return Err(edit_error(
                    "subsystem can only be added under package or subsystem",
                ));
            }
            let name = unique_u_child_name(&doc, target, "subsystem", "NewSubsystem");
            let child = doc.nodes.len();
            doc.nodes.push(new_u_node(
                "subsystem",
                vec![("name".to_string(), name)],
                Some(target),
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddComponent => {
            if !matches!(target_tag.as_str(), "package" | "subsystem" | "component") {
                return Err(edit_error(
                    "component can only be added under package, subsystem, or component",
                ));
            }
            let name = unique_u_child_name(&doc, target, "component", "NewComponent");
            let child = doc.nodes.len();
            doc.nodes.push(new_u_node(
                "component",
                vec![("name".to_string(), name)],
                Some(target),
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddInterface => {
            if !matches!(target_tag.as_str(), "package" | "subsystem" | "component") {
                return Err(edit_error(
                    "interface can only be added under package, subsystem, or component",
                ));
            }
            let name = unique_u_child_name(&doc, target, "interface", "NewInterface");
            let child = doc.nodes.len();
            doc.nodes.push(new_u_node(
                "interface",
                vec![
                    ("name".to_string(), name),
                    ("role".to_string(), "provides".to_string()),
                ],
                Some(target),
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddAttribute => {
            if target_tag != "interface" {
                return Err(edit_error("attribute can only be added under interface"));
            }
            let name = unique_u_child_name(&doc, target, "attribute", "NewAttribute");
            let child = doc.nodes.len();
            doc.nodes.push(new_u_node(
                "attribute",
                vec![
                    ("name".to_string(), name),
                    ("type".to_string(), "u32".to_string()),
                ],
                Some(target),
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddOperation => {
            if target_tag != "interface" {
                return Err(edit_error("operation can only be added under interface"));
            }
            let name = unique_u_child_name(&doc, target, "operation", "NewOperation");
            let child = doc.nodes.len();
            doc.nodes.push(new_u_node(
                "operation",
                vec![
                    ("name".to_string(), name),
                    ("type".to_string(), "void".to_string()),
                ],
                Some(target),
                true,
            ));
            doc.nodes[target].children.push(child);
        }
        ElementAction::AddDependency => {
            append_umodel_relation(&mut doc, target, umodel_core::DEPENDENCY_TAG)?;
        }
        ElementAction::AddRealize => {
            append_umodel_relation(&mut doc, target, umodel_core::REALIZE_TAG)?;
        }
        ElementAction::Delete => {
            if target == doc.root || target_tag == "umodel" {
                return Err(edit_error("cannot delete umodel root"));
            }
            let parent = doc.nodes[target]
                .parent
                .ok_or_else(|| edit_error("target has no parent"))?;
            doc.nodes[parent].children.retain(|&child| child != target);
        }
        ElementAction::AddDirectory => {
            return Err(edit_error("directory can only be added to qmodel"));
        }
        ElementAction::AddFile => {
            return Err(edit_error("file can only be added to qmodel"));
        }
        ElementAction::AddClass => {
            return Err(edit_error("class can only be added to qmodel"));
        }
        ElementAction::AddStatechart => {
            return Err(edit_error("statechart can only be added to qmodel"));
        }
        ElementAction::AddState => {
            return Err(edit_error("state can only be added to qmodel"));
        }
        ElementAction::AddTransition => {
            return Err(edit_error("transition can only be added to qmodel"));
        }
        ElementAction::AddPeerState => {
            return Err(edit_error("peer state can only be added to qmodel"));
        }
    }
    Ok(uxml::write(&doc))
}

fn add_qmodel_branch(
    text: &str,
    target_path: &[usize],
    guard: Option<&str>,
) -> Result<String, ModelEditError> {
    let mut doc = qxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let target = q_node_at_path(&doc, target_path)?;
    let tag = doc.nodes[target].tag.clone();
    if !matches!(tag.as_str(), "tran" | "choice" | "else") {
        return Err(edit_error(
            "choice branch requires a transition or branch node",
        ));
    }
    if qxml::attr(&doc, target, "target").is_some() {
        return Err(edit_error(
            "only an internal transition or branch (no target) can receive choice branches",
        ));
    }
    let has_choice = doc.nodes[target]
        .children
        .iter()
        .any(|&child| doc.nodes[child].tag == "choice");
    let has_else = doc.nodes[target]
        .children
        .iter()
        .any(|&child| doc.nodes[child].tag == "else");
    if let Some(raw_guard) = guard {
        let lines = normalize_block_lines(raw_guard);
        if lines.iter().any(|line| line.contains("]]>")) {
            return Err(edit_error("\"]]>\" in guard"));
        }
        let branch = doc.nodes.len();
        doc.nodes
            .push(new_q_node("choice", Vec::new(), Some(target), None, false));
        let guard_node = doc.nodes.len();
        doc.nodes.push(new_q_node(
            "guard",
            Vec::new(),
            Some(branch),
            Some(lines),
            false,
        ));
        doc.nodes[branch].children.push(guard_node);
        let insert_pos = doc.nodes[target]
            .children
            .iter()
            .position(|&child| doc.nodes[child].tag == "else")
            .unwrap_or(doc.nodes[target].children.len());
        doc.nodes[target].children.insert(insert_pos, branch);
    } else {
        if has_else {
            return Err(edit_error("choice chain already has an else branch"));
        }
        if !has_choice {
            return Err(edit_error("add an if branch before adding else"));
        }
        let branch = doc.nodes.len();
        doc.nodes
            .push(new_q_node("else", Vec::new(), Some(target), None, true));
        doc.nodes[target].children.push(branch);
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

fn umodel_sibling_swap(doc: &uxml::Doc, node: usize, delta: i32) -> Option<(usize, usize, usize)> {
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

fn move_umodel_sibling(
    text: &str,
    target_path: &[usize],
    delta: i32,
) -> Result<String, ModelEditError> {
    let mut doc = uxml::parse(text).map_err(|error| edit_error(error.to_string()))?;
    let node = u_node_at_path(&doc, target_path)?;
    let Some((parent, from, to)) = umodel_sibling_swap(&doc, node, delta) else {
        return Ok(text.to_string());
    };
    doc.nodes[parent].children.swap(from, to);
    Ok(uxml::write(&doc))
}

#[cfg(test)]
mod tests {
    use super::{
        ElementAction, InspectorEdit, InspectorEditControl, ModelEditKind, ModelEditSpec,
        ModelEditing, branch_info, editable_fields, path_for_node,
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

    fn child_node_q(doc: &qmodel_core::xml::Doc, parent: usize, tag: &str) -> usize {
        doc.nodes[parent]
            .children
            .iter()
            .copied()
            .find(|&child| doc.nodes[child].tag == tag)
            .unwrap()
    }

    fn named_node_u(doc: &umodel_core::xml::Doc, tag: &str, name: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| {
                doc.nodes[i].tag == tag && umodel_core::xml::attr(doc, i, "name") == Some(name)
            })
            .unwrap()
    }

    fn assert_valid_model(format: ModelFormat, text: &str) {
        assert!(ModelCore::parse(format, text).is_ok(), "parse failed:\n{text}");
        let errors: Vec<_> = ModelCore::validate(format, text)
            .into_iter()
            .filter(|d| d.severity == crate::application::model_core::DiagnosticSeverity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}\n{text}");
    }

    fn umodel_kind_fixture() -> &'static str {
        r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="Root">
        <package name="NestedPkg">
            <component name="DeepComp"/>
        </package>
        <component name="OuterComp">
            <dependency to="RefTarget" label="short"/>
            <realize to="Root::QualifiedIface" label="qualified"/>
            <note><![CDATA[outer note]]></note>
            <component name="InnerComp"/>
        </component>
        <subsystem name="OuterSub">
            <subsystem name="InnerSub"/>
        </subsystem>
        <interface name="Api" role="provides"/>
        <interface name="QualifiedIface" role="provides"/>
        <component name="RefTarget"/>
    </package>
</umodel>
"#
    }

    fn umodel_kind_field(
        parsed: &crate::application::model_core::ParsedModel,
        node: usize,
    ) -> InspectorEdit {
        editable_fields(parsed, node)
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::ElementKind)
            .expect("element kind field")
    }

    fn assert_umodel_kind_options(
        parsed: &crate::application::model_core::ParsedModel,
        node: usize,
        expected: &[&str],
    ) {
        let options = match umodel_kind_field(parsed, node).control {
            InspectorEditControl::Select(options) => options,
            InspectorEditControl::Text => panic!("Kind field must use Select"),
        };
        let expected: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
        assert_eq!(options, expected);
    }

    #[test]
    fn umodel_kind_options_reflect_parent_child_and_relation_constraints() {
        let text = umodel_kind_fixture();
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        assert_valid_model(ModelFormat::UModel, text);

        let root = named_node_u(&doc, "package", "Root");
        let root_kind = umodel_kind_field(&parsed, root);
        assert_eq!(root_kind.label, "Kind");
        assert_eq!(root_kind.target, ModelEditKind::ElementKind);
        assert_eq!(root_kind.value, "package");
        assert!(!root_kind.multiline);
        assert_umodel_kind_options(&parsed, root, &["package"]);

        let nested_pkg = named_node_u(&doc, "package", "NestedPkg");
        assert_umodel_kind_options(
            &parsed,
            nested_pkg,
            &["package", "subsystem", "component"],
        );

        let outer_comp = named_node_u(&doc, "component", "OuterComp");
        assert_umodel_kind_options(&parsed, outer_comp, &["subsystem", "component"]);

        let inner_comp = named_node_u(&doc, "component", "InnerComp");
        assert_umodel_kind_options(&parsed, inner_comp, &["component"]);

        let outer_sub = named_node_u(&doc, "subsystem", "OuterSub");
        assert_umodel_kind_options(&parsed, outer_sub, &["package", "subsystem"]);

        let inner_sub = named_node_u(&doc, "subsystem", "InnerSub");
        assert_umodel_kind_options(&parsed, inner_sub, &["subsystem", "component"]);

        let short_target = named_node_u(&doc, "component", "RefTarget");
        assert_umodel_kind_options(&parsed, short_target, &["subsystem", "component"]);

        let interface = named_node_u(&doc, "interface", "Api");
        assert!(!editable_fields(&parsed, interface)
            .iter()
            .any(|edit| edit.target == ModelEditKind::ElementKind));
        let qualified_interface = named_node_u(&doc, "interface", "QualifiedIface");
        assert!(!editable_fields(&parsed, qualified_interface)
            .iter()
            .any(|edit| edit.target == ModelEditKind::ElementKind));
    }

    #[test]
    fn umodel_kind_conversions_preserve_content_and_validate() {
        let text = umodel_kind_fixture();
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let path = |node: usize| path_for_node(&parsed, node).unwrap();

        let outer_comp = named_node_u(&doc, "component", "OuterComp");
        let converted = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path(outer_comp),
                target: ModelEditKind::ElementKind,
                value: "subsystem".into(),
            },
        )
        .unwrap();
        assert_valid_model(ModelFormat::UModel, &converted);
        assert!(converted.contains("<subsystem name=\"OuterComp\">"));
        assert!(converted.contains("<component name=\"InnerComp\"/>"));
        assert!(converted.contains("outer note"));
        let converted_doc = match &ModelCore::parse(ModelFormat::UModel, &converted).unwrap() {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let converted_outer = named_node_u(&converted_doc, "subsystem", "OuterComp");
        assert_eq!(
            umodel_core::xml::attr(&converted_doc, converted_outer, "name"),
            Some("OuterComp")
        );
        assert_eq!(
            umodel_core::xml::block_text(&converted_doc, converted_outer, "note").as_deref(),
            Some("outer note")
        );
        let child_tags: Vec<_> = converted_doc.nodes[converted_outer]
            .children
            .iter()
            .map(|&child| converted_doc.nodes[child].tag.as_str())
            .collect();
        assert_eq!(
            child_tags,
            vec!["dependency", "realize", "note", "component"]
        );

        let deep_comp = named_node_u(&doc, "component", "DeepComp");
        let converted = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path(deep_comp),
                target: ModelEditKind::ElementKind,
                value: "package".into(),
            },
        )
        .unwrap();
        assert_valid_model(ModelFormat::UModel, &converted);
        assert!(converted.contains("<package name=\"DeepComp\"/>"));

        let nested_pkg = named_node_u(&doc, "package", "NestedPkg");
        let converted = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path(nested_pkg),
                target: ModelEditKind::ElementKind,
                value: "subsystem".into(),
            },
        )
        .unwrap();
        assert_valid_model(ModelFormat::UModel, &converted);
        assert!(converted.contains("<subsystem name=\"NestedPkg\">"));
        assert!(converted.contains("<component name=\"DeepComp\"/>"));

        let inner_sub = named_node_u(&doc, "subsystem", "InnerSub");
        let converted = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path(inner_sub),
                target: ModelEditKind::ElementKind,
                value: "component".into(),
            },
        )
        .unwrap();
        assert_valid_model(ModelFormat::UModel, &converted);
        assert!(converted.contains("<component name=\"InnerSub\"/>"));

        let relation_target = named_node_u(&doc, "component", "RefTarget");
        let converted = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path(relation_target),
                target: ModelEditKind::ElementKind,
                value: "subsystem".into(),
            },
        )
        .unwrap();
        assert_valid_model(ModelFormat::UModel, &converted);
        assert!(converted.contains("<subsystem name=\"RefTarget\"/>"));
        assert!(converted.contains("to=\"RefTarget\""));
    }

    #[test]
    fn umodel_kind_conversion_rejects_invalid_constraints() {
        let text = umodel_kind_fixture();
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let kind_spec = |node: usize, kind: &str| ModelEditSpec {
            path: path_for_node(&parsed, node).unwrap(),
            target: ModelEditKind::ElementKind,
            value: kind.into(),
        };

        let inner_comp = named_node_u(&doc, "component", "InnerComp");
        for blocked in ["package", "subsystem"] {
            let error =
                ModelEditing::apply(ModelFormat::UModel, text, &kind_spec(inner_comp, blocked))
                    .unwrap_err();
            assert!(
                error.message.contains("not allowed inside component"),
                "{error}"
            );
        }

        let outer_sub = named_node_u(&doc, "subsystem", "OuterSub");
        let error = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &kind_spec(outer_sub, "component"),
        )
        .unwrap_err();
        assert!(error.message.contains("cannot become component"), "{error}");
        assert!(error.message.contains("subsystem"), "{error}");

        let relation_target = named_node_u(&doc, "component", "RefTarget");
        let error = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &kind_spec(relation_target, "package"),
        )
        .unwrap_err();
        assert!(error.message.contains("cannot become package"), "{error}");
        assert!(error.message.contains("target"), "{error}");

        let outer_comp = named_node_u(&doc, "component", "OuterComp");
        let error = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &kind_spec(outer_comp, "package"),
        )
        .unwrap_err();
        assert!(error.message.contains("cannot become package"), "{error}");
        assert!(error.message.contains("realize"), "{error}");

        let error = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &kind_spec(outer_comp, "interface"),
        )
        .unwrap_err();
        assert!(
            error
                .message
                .contains("must be package, subsystem, or component"),
            "{error}"
        );

        let interface = named_node_u(&doc, "interface", "Api");
        let error = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &kind_spec(interface, "component"),
        )
        .unwrap_err();
        assert!(
            error
                .message
                .contains("requires package, subsystem, or component"),
            "{error}"
        );
    }

    #[test]
    fn umodel_kind_same_kind_is_noop_and_qmodel_rejects_kind_edit() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">

    <package name="App">

        <component name="Window"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let window = named_node_u(&doc, "component", "Window");
        let unchanged = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, window).unwrap(),
                target: ModelEditKind::ElementKind,
                value: "component".into(),
            },
        )
        .unwrap();
        assert_eq!(unchanged, text);
        assert_valid_model(ModelFormat::UModel, &unchanged);

        let qmodel_text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo"/>
</model>
"#;
        let parsed_q = ModelCore::parse(ModelFormat::QModel, qmodel_text).unwrap();
        let doc_q = match &parsed_q {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let package = named_node_q(&doc_q, "package", "Demo");
        assert!(!editable_fields(&parsed_q, package)
            .iter()
            .any(|edit| edit.target == ModelEditKind::ElementKind));
        let error = ModelEditing::apply(
            ModelFormat::QModel,
            qmodel_text,
            &ModelEditSpec {
                path: path_for_node(&parsed_q, package).unwrap(),
                target: ModelEditKind::ElementKind,
                value: "component".into(),
            },
        )
        .unwrap_err();
        assert!(
            error.message.contains("not supported for qmodel"),
            "{error}"
        );
    }

    #[test]
    fn qmodel_file_text_edits_create_replace_and_remove() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo"/>
<file path="src/main.rs"/>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let file = named_node_q_file(&doc, "src/main.rs");
        let path = path_for_node(&parsed, file).unwrap();

        let create = ModelEditSpec {
            path: path.clone(),
            target: ModelEditKind::FileText,
            value: "fn main() {\n    let x = 1;\n}".into(),
        };
        let created = ModelEditing::apply(ModelFormat::QModel, text, &create).unwrap();
        assert!(created.contains("<text><![CDATA["));
        assert!(created.contains("fn main() {"));
        assert!(created.contains("let x = 1;"));
        assert_valid_model(ModelFormat::QModel, &created);

        let parsed_created = ModelCore::parse(ModelFormat::QModel, &created).unwrap();
        let doc_created = match &parsed_created {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let file_created = named_node_q_file(&doc_created, "src/main.rs");
        assert_eq!(
            qmodel_core::xml::block_text(&doc_created, file_created, "text").as_deref(),
            Some("fn main() {\n    let x = 1;\n}")
        );

        let replace = ModelEditSpec {
            path: path_for_node(&parsed_created, file_created).unwrap(),
            target: ModelEditKind::FileText,
            value: "fn main() {\n    let x = 2;\n}\n".into(),
        };
        let replaced = ModelEditing::apply(ModelFormat::QModel, &created, &replace).unwrap();
        assert!(!replaced.contains("let x = 1;"));
        assert!(replaced.contains("let x = 2;"));
        assert_eq!(replaced.matches("<text>").count(), 1);
        assert_valid_model(ModelFormat::QModel, &replaced);

        let parsed_replaced = ModelCore::parse(ModelFormat::QModel, &replaced).unwrap();
        let doc_replaced = match &parsed_replaced {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let file_replaced = named_node_q_file(&doc_replaced, "src/main.rs");
        let remove = ModelEditSpec {
            path: path_for_node(&parsed_replaced, file_replaced).unwrap(),
            target: ModelEditKind::FileText,
            value: " \n\t".into(),
        };
        let removed = ModelEditing::apply(ModelFormat::QModel, &replaced, &remove).unwrap();
        assert!(!removed.contains("<text>"));
        assert!(removed.contains("<file path=\"src/main.rs\"/>"));
        assert_valid_model(ModelFormat::QModel, &removed);

        let package = named_node_q(&doc, "package", "Demo");
        let wrong = ModelEditSpec {
            path: path_for_node(&parsed, package).unwrap(),
            target: ModelEditKind::FileText,
            value: "text".into(),
        };
        let error = ModelEditing::apply(ModelFormat::QModel, text, &wrong).unwrap_err();
        assert!(error.message.contains("file element"), "{error}");
    }

    #[test]
    fn umodel_rejects_file_text_edit() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<umodel format="umodel-1">
    <package name="App"/>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let package = named_node_u(&doc, "package", "App");
        let spec = ModelEditSpec {
            path: path_for_node(&parsed, package).unwrap(),
            target: ModelEditKind::FileText,
            value: "text".into(),
        };
        assert!(ModelEditing::apply(ModelFormat::UModel, text, &spec).is_err());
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
        let visibility = edits
            .iter()
            .find(|edit| edit.label == "Visibility")
            .expect("missing Visibility field");
        assert_eq!(visibility.value, "public");
        assert!(matches!(
            &visibility.control,
            InspectorEditControl::Select(options) if options == &vec!["public".to_string(), "private".to_string()]
        ));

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
    fn inspector_target_history_and_prologue_controls_follow_topology() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="top"/>
<state name="top">
<initial target="child"/>
<history type="shallow" target="child"/>
<tran trig="A" target="other"/>
<tran trig="I"/>
</state>
<state name="child" super="top">
<tran trig="B" target="other"/>
</state>
<state name="grand" super="child"/>
<state name="other"/>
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
        let options = |node: usize, label: &str| -> Vec<String> {
            let edit = editable_fields(&parsed, node)
                .into_iter()
                .find(|edit| edit.label == label)
                .unwrap_or_else(|| panic!("missing inspector field {label}"));
            match edit.control {
                InspectorEditControl::Select(options) => options,
                InspectorEditControl::Text => panic!("{label} is not a select"),
            }
        };

        let statechart = named_node_q_tag(&doc, "statechart");
        let top_initial = qmodel_core::xml::kids(&doc, statechart, "initial")[0];
        assert_eq!(
            options(top_initial, "Target"),
            vec!["top", "child", "grand", "other"]
        );
        assert_eq!(
            editable_fields(&parsed, top_initial)
                .into_iter()
                .find(|edit| edit.target == ModelEditKind::Target)
                .unwrap()
                .value,
            "top"
        );

        let top = named_node_q(&doc, "state", "top");
        let state_initial = qmodel_core::xml::kids(&doc, top, "initial")[0];
        assert_eq!(options(state_initial, "Target"), vec!["child", "grand"]);

        let history = qmodel_core::xml::kids(&doc, top, "history")[0];
        assert_eq!(options(history, "Target"), vec!["child", "grand"]);
        let history_edits = editable_fields(&parsed, history);
        let history_type = history_edits
            .iter()
            .find(|edit| edit.label == "History type")
            .unwrap();
        assert_eq!(history_type.value, "shallow");
        assert_eq!(
            history_type.control,
            InspectorEditControl::Select(vec!["shallow".into(), "deep".into()])
        );

        let tran_a = (0..doc.nodes.len())
            .find(|&idx| {
                doc.nodes[idx].tag == "tran"
                    && qmodel_core::xml::attr(&doc, idx, "trig") == Some("A")
            })
            .unwrap();
        assert_eq!(
            options(tran_a, "Target"),
            vec![
                "INTERNAL",
                "top (via history)",
                "top",
                "child",
                "grand",
                "other"
            ]
        );
        let tran_i = (0..doc.nodes.len())
            .find(|&idx| {
                doc.nodes[idx].tag == "tran"
                    && qmodel_core::xml::attr(&doc, idx, "trig") == Some("I")
            })
            .unwrap();
        let internal_value = editable_fields(&parsed, tran_i)
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::Target)
            .unwrap()
            .value;
        assert_eq!(internal_value, "INTERNAL");

        let tran_connect = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, tran_a).unwrap(),
                target: ModelEditKind::Target,
                value: "top (via history)".into(),
            },
        )
        .unwrap();
        assert!(tran_connect.contains("<tran trig=\"A\" target=\"top\" via=\"history\"/>"));
        let tran_connect_parsed = ModelCore::parse(ModelFormat::QModel, &tran_connect).unwrap();
        let tran_connect_doc = match &tran_connect_parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let tran_connect_node = (0..tran_connect_doc.nodes.len())
            .find(|&idx| {
                tran_connect_doc.nodes[idx].tag == "tran"
                    && qmodel_core::xml::attr(tran_connect_doc, idx, "trig") == Some("A")
            })
            .unwrap();
        let cleared = ModelEditing::apply(
            ModelFormat::QModel,
            &tran_connect,
            &ModelEditSpec {
                path: path_for_node(&tran_connect_parsed, tran_connect_node).unwrap(),
                target: ModelEditKind::Target,
                value: "INTERNAL".into(),
            },
        )
        .unwrap();
        assert!(cleared.contains("<tran trig=\"A\"/>"));

        let state_edit = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, top).unwrap(),
                target: ModelEditKind::Block("prologue"),
                value: "prepare_enter();".into(),
            },
        )
        .unwrap();
        assert!(state_edit.contains("<prologue><![CDATA["));
        assert!(state_edit.contains("prepare_enter();"));
        let state_edits = editable_fields(&parsed, top);
        let super_edit = state_edits
            .iter()
            .find(|edit| edit.label == "Super")
            .unwrap();
        assert_eq!(super_edit.value, "(top-level)");
        assert_eq!(
            super_edit.control,
            InspectorEditControl::Select(vec!["(top-level)".into(), "other".into()])
        );
        let state_super = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, top).unwrap(),
                target: ModelEditKind::Attribute("super"),
                value: "other".into(),
            },
        )
        .unwrap();
        assert!(state_super.contains("<state name=\"top\" super=\"other\">"));
        let history_edit = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, history).unwrap(),
                target: ModelEditKind::Attribute("type"),
                value: "deep".into(),
            },
        )
        .unwrap();
        assert!(history_edit.contains("<history type=\"deep\" target=\"child\"/>"));
    }

    #[test]
    fn qmodel_state_history_add_follows_composite_and_initial_rules() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="P">
<class name="C">
<statechart evt="Evt">
<initial target="comp"/>
<state name="comp">
<initial target="child"/>
</state>
<state name="child" super="comp"/>
<state name="no_initial">
<entry><![CDATA[x();]]></entry>
</state>
<state name="no_initial_child" super="no_initial"/>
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
        let comp = named_node_q(&doc, "state", "comp");
        let comp_edits = editable_fields(&parsed, comp);
        let history_edit = comp_edits
            .iter()
            .find(|edit| edit.label == "History")
            .unwrap();
        assert_eq!(history_edit.target, ModelEditKind::History);
        assert_eq!(history_edit.value, "");
        assert_eq!(
            history_edit.control,
            InspectorEditControl::Select(vec!["Add shallow".into(), "Add deep".into()])
        );

        let added = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, comp).unwrap(),
                target: ModelEditKind::History,
                value: "Add shallow".into(),
            },
        )
        .unwrap();
        assert!(added.contains("<history type=\"shallow\" target=\"child\"/>"));
        let added_parsed = ModelCore::parse(ModelFormat::QModel, &added).unwrap();
        let added_doc = match &added_parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let comp_after = named_node_q(added_doc, "state", "comp");
        let added_edit = editable_fields(&added_parsed, comp_after)
            .into_iter()
            .find(|edit| edit.label == "History")
            .unwrap();
        assert_eq!(added_edit.value, "shallow");
        assert_eq!(
            added_edit.control,
            InspectorEditControl::Select(vec!["shallow".into(), "deep".into()])
        );

        let changed = ModelEditing::apply(
            ModelFormat::QModel,
            &added,
            &ModelEditSpec {
                path: path_for_node(&added_parsed, comp_after).unwrap(),
                target: ModelEditKind::History,
                value: "deep".into(),
            },
        )
        .unwrap();
        assert!(changed.contains("<history type=\"deep\" target=\"child\"/>"));

        let changed_parsed = ModelCore::parse(ModelFormat::QModel, &changed).unwrap();
        let changed_doc = match &changed_parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let history = named_node_q_tag(changed_doc, "history");
        let deleted = ModelEditing::apply_action(
            ModelFormat::QModel,
            &changed,
            &path_for_node(&changed_parsed, history).unwrap(),
            ElementAction::Delete,
        )
        .unwrap();
        assert!(!deleted.contains("<history"));

        let no_initial = named_node_q(&doc, "state", "no_initial");
        let error = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, no_initial).unwrap(),
                target: ModelEditKind::History,
                value: "Add deep".into(),
            },
        )
        .unwrap_err();
        assert!(
            error.message.contains("needs an initial transition first"),
            "{error}"
        );

        let leaf = named_node_q(&doc, "state", "child");
        let error = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, leaf).unwrap(),
                target: ModelEditKind::History,
                value: "Add shallow".into(),
            },
        )
        .unwrap_err();
        assert!(error.message.contains("has no substates"), "{error}");
    }

    #[test]
    fn choice_branch_add_is_internal_only_and_keeps_if_else_if_else_order() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="P">
<class name="C">
<statechart evt="Evt">
<initial target="a"/>
<state name="a">
<tran trig="X"/>
<tran trig="Y" target="b"/>
<tran trig="Z"/>
</state>
<state name="b"/>
</statechart>
</class>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let state = named_node_q(doc, "state", "a");
        let find_tran = |doc: &qmodel_core::xml::Doc, trig: &str| {
            (0..doc.nodes.len())
                .find(|&idx| {
                    doc.nodes[idx].tag == "tran"
                        && qmodel_core::xml::attr(doc, idx, "trig") == Some(trig)
                })
                .unwrap()
        };
        let tran_x = find_tran(doc, "X");
        let tran_y = find_tran(doc, "Y");
        let tran_z = find_tran(doc, "Z");
        assert_eq!(state, doc.nodes[tran_x].parent.unwrap());

        let x_edits = editable_fields(&parsed, tran_x);
        assert!(!x_edits.iter().any(|edit| edit.label == "Guard"));
        let info_x = branch_info(&parsed, tran_x).unwrap();
        assert!(info_x.target_internal);
        assert!(!info_x.has_choice && !info_x.has_else);
        let info_y = branch_info(&parsed, tran_y).unwrap();
        assert!(!info_y.target_internal);

        let parse_q = |source: &str| match ModelCore::parse(ModelFormat::QModel, source).unwrap() {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let branch_tags = |doc: &qmodel_core::xml::Doc, node: usize| -> Vec<String> {
            doc.nodes[node]
                .children
                .iter()
                .filter_map(|&child| {
                    let tag = doc.nodes[child].tag.as_str();
                    matches!(tag, "choice" | "else").then(|| tag.to_string())
                })
                .collect()
        };
        let guards = |doc: &qmodel_core::xml::Doc, node: usize| -> Vec<String> {
            doc.nodes[node]
                .children
                .iter()
                .filter(|&&child| doc.nodes[child].tag == "choice")
                .map(|&child| qmodel_core::xml::block_text(doc, child, "guard").unwrap_or_default())
                .collect()
        };

        let first = ModelEditing::add_branch(
            ModelFormat::QModel,
            text,
            &path_for_node(&parsed, tran_x).unwrap(),
            Some("g1"),
        )
        .unwrap();
        let doc1 = parse_q(&first);
        let x1 = find_tran(&doc1, "X");
        assert_eq!(branch_tags(&doc1, x1), vec!["choice"]);
        assert_eq!(guards(&doc1, x1), vec!["g1"]);

        let second = ModelEditing::add_branch(
            ModelFormat::QModel,
            &first,
            &path_for_node(&ModelCore::parse(ModelFormat::QModel, &first).unwrap(), x1).unwrap(),
            Some("g2"),
        )
        .unwrap();
        let parsed2 = ModelCore::parse(ModelFormat::QModel, &second).unwrap();
        let doc2 = match &parsed2 {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let x2 = find_tran(&doc2, "X");
        assert_eq!(branch_tags(&doc2, x2), vec!["choice", "choice"]);
        assert_eq!(guards(&doc2, x2), vec!["g1", "g2"]);

        let third = ModelEditing::add_branch(
            ModelFormat::QModel,
            &second,
            &path_for_node(&parsed2, x2).unwrap(),
            None,
        )
        .unwrap();
        let parsed3 = ModelCore::parse(ModelFormat::QModel, &third).unwrap();
        let doc3 = match &parsed3 {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let x3 = find_tran(&doc3, "X");
        assert_eq!(branch_tags(&doc3, x3), vec!["choice", "choice", "else"]);

        let fourth = ModelEditing::add_branch(
            ModelFormat::QModel,
            &third,
            &path_for_node(&parsed3, x3).unwrap(),
            Some("g3"),
        )
        .unwrap();
        let parsed4 = ModelCore::parse(ModelFormat::QModel, &fourth).unwrap();
        let doc4 = match &parsed4 {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let x4 = find_tran(&doc4, "X");
        assert_eq!(
            branch_tags(&doc4, x4),
            vec!["choice", "choice", "choice", "else"]
        );
        assert_eq!(guards(&doc4, x4), vec!["g1", "g2", "g3"]);
        assert!(
            ModelCore::validate(ModelFormat::QModel, &fourth)
                .iter()
                .all(|diagnostic| diagnostic.severity
                    != crate::application::model_core::DiagnosticSeverity::Error)
        );
        let info_x4 = branch_info(&parsed4, x4).unwrap();
        assert!(info_x4.target_internal && info_x4.has_choice && info_x4.has_else);
        let first_choice = doc4.nodes[x4]
            .children
            .iter()
            .copied()
            .find(|&child| doc4.nodes[child].tag == "choice")
            .unwrap();
        let choice_edits = editable_fields(&parsed4, first_choice);
        assert!(choice_edits.iter().any(|edit| edit.label == "Guard"));
        assert!(choice_edits.iter().any(|edit| edit.label == "Action"));
        let action_edit = choice_edits
            .iter()
            .find(|edit| edit.label == "Action")
            .unwrap();
        let with_action = ModelEditing::apply(
            ModelFormat::QModel,
            &fourth,
            &ModelEditSpec {
                path: path_for_node(&parsed4, first_choice).unwrap(),
                target: action_edit.target,
                value: "me->count += 1;".into(),
            },
        )
        .unwrap();
        assert_valid_model(ModelFormat::QModel, &with_action);
        let parsed_action = ModelCore::parse(ModelFormat::QModel, &with_action).unwrap();
        let doc_action = match &parsed_action {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let x_action = find_tran(doc_action, "X");
        let first_action_branch = child_node_q(doc_action, x_action, "choice");
        assert_eq!(
            qmodel_core::xml::block_text(doc_action, first_action_branch, "guard").as_deref(),
            Some("g1")
        );
        assert_eq!(
            qmodel_core::xml::block_text(doc_action, first_action_branch, "action").as_deref(),
            Some("me->count += 1;")
        );
        let child_tags: Vec<_> = doc_action.nodes[first_action_branch]
            .children
            .iter()
            .map(|&child| doc_action.nodes[child].tag.as_str())
            .collect();
        assert_eq!(child_tags, vec!["guard", "action"]);

        let parsed4_x = ModelCore::parse(ModelFormat::QModel, &fourth).unwrap();
        let doc4_x = match &parsed4_x {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let x4b = find_tran(doc4_x, "X");
        let duplicate_else = ModelEditing::add_branch(
            ModelFormat::QModel,
            &fourth,
            &path_for_node(&parsed4_x, x4b).unwrap(),
            None,
        )
        .unwrap_err();
        assert!(duplicate_else.message.contains("already has an else"));

        let parsed_orig = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc_orig = match &parsed_orig {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let external_error = ModelEditing::add_branch(
            ModelFormat::QModel,
            text,
            &path_for_node(&parsed_orig, find_tran(doc_orig, "Y")).unwrap(),
            Some("g"),
        )
        .unwrap_err();
        assert!(external_error.message.contains("internal transition"));
        let else_first = ModelEditing::add_branch(
            ModelFormat::QModel,
            text,
            &path_for_node(&parsed_orig, find_tran(doc_orig, "Z")).unwrap(),
            None,
        )
        .unwrap_err();
        assert!(else_first.message.contains("add an if branch"));
        let empty_guard = ModelEditing::add_branch(
            ModelFormat::QModel,
            text,
            &path_for_node(&parsed_orig, find_tran(doc_orig, "Z")).unwrap(),
            Some(""),
        )
        .unwrap();
        let parsed_empty = ModelCore::parse(ModelFormat::QModel, &empty_guard).unwrap();
        let doc_empty = match &parsed_empty {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let z_empty = find_tran(doc_empty, "Z");
        assert_eq!(branch_tags(doc_empty, z_empty), vec!["choice"]);
        assert_eq!(guards(doc_empty, z_empty), vec![""]);

        let parsed_before_delete = ModelCore::parse(ModelFormat::QModel, &first).unwrap();
        let doc_before_delete = match &parsed_before_delete {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let x_before_delete = find_tran(doc_before_delete, "X");
        let branch_node = child_node_q(doc_before_delete, x_before_delete, "choice");
        let branch_path = path_for_node(&parsed_before_delete, branch_node).unwrap();
        let deleted = ModelEditing::apply_action(
            ModelFormat::QModel,
            &first,
            &branch_path,
            ElementAction::Delete,
        )
        .unwrap();
        let parsed_deleted = ModelCore::parse(ModelFormat::QModel, &deleted).unwrap();
        let doc_deleted = match &parsed_deleted {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let x_deleted = find_tran(doc_deleted, "X");
        assert!(branch_tags(doc_deleted, x_deleted).is_empty());
        assert!(
            ModelCore::validate(ModelFormat::QModel, &deleted)
                .iter()
                .all(|diagnostic| diagnostic.severity
                    != crate::application::model_core::DiagnosticSeverity::Error)
        );
        let _ = tran_z;
    }

    #[test]
    fn existing_internal_choice_branch_can_receive_nested_choice() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="P">
<class name="C">
<statechart evt="Evt">
<initial target="idle"/>
<state name="idle">
<tran trig="X"/>
</state>
<state name="done"/>
</statechart>
</class>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let tran = (0..doc.nodes.len())
            .find(|&idx| doc.nodes[idx].tag == "tran")
            .unwrap();
        let first = ModelEditing::add_branch(
            ModelFormat::QModel,
            text,
            &path_for_node(&parsed, tran).unwrap(),
            Some("outer"),
        )
        .unwrap();
        let parsed1 = ModelCore::parse(ModelFormat::QModel, &first).unwrap();
        let doc1 = match &parsed1 {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let tran1 = (0..doc1.nodes.len())
            .find(|&idx| doc1.nodes[idx].tag == "tran")
            .unwrap();
        let choice = child_node_q(doc1, tran1, "choice");
        let nested = ModelEditing::add_branch(
            ModelFormat::QModel,
            &first,
            &path_for_node(&parsed1, choice).unwrap(),
            Some("inner"),
        )
        .unwrap();
        let parsed2 = ModelCore::parse(ModelFormat::QModel, &nested).unwrap();
        let doc2 = match &parsed2 {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let tran2 = (0..doc2.nodes.len())
            .find(|&idx| doc2.nodes[idx].tag == "tran")
            .unwrap();
        let outer = child_node_q(doc2, tran2, "choice");
        assert_eq!(
            qmodel_core::xml::block_text(doc2, outer, "guard").as_deref(),
            Some("outer")
        );
        let inner = child_node_q(doc2, outer, "choice");
        assert_eq!(
            qmodel_core::xml::block_text(doc2, inner, "guard").as_deref(),
            Some("inner")
        );
        assert!(
            ModelCore::validate(ModelFormat::QModel, &nested)
                .iter()
                .all(|diagnostic| diagnostic.severity
                    != crate::application::model_core::DiagnosticSeverity::Error)
        );
    }

    #[test]
    fn umodel_role_label_and_note_edits_reparse() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <interface name="IContract" role="provides"/>
        <component name="Window">
            <dependency to="App::IContract" label="lends"/>
        </component>
    </package>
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
        let role_edit = edits
            .iter()
            .find(|edit| edit.label == "Role")
            .expect("Role edit");
        assert_eq!(role_edit.value, "provides");
        assert_eq!(
            role_edit.control,
            InspectorEditControl::Select(vec!["provides".into(), "requires".into()])
        );
        let role = ModelEditSpec {
            path: path.clone(),
            target: ModelEditKind::Attribute("role"),
            value: "requires".into(),
        };
        let edited = ModelEditing::apply(ModelFormat::UModel, text, &role).unwrap();
        assert!(edited.contains("<interface name=\"IContract\" role=\"requires\"/>"));
        let invalid_role = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: path.clone(),
                target: ModelEditKind::Attribute("role"),
                value: "provider".into(),
            },
        )
        .unwrap_err();
        assert!(invalid_role.message.contains("provides or requires"));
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
        assert!(
            ModelCore::validate(ModelFormat::QModel, &moved_dir)
                .iter()
                .all(|d| d.severity != crate::application::model_core::DiagnosticSeverity::Error)
        );

        let parsed = ModelCore::parse(ModelFormat::QModel, &moved_dir).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let dir = named_node_q_file(&doc, "other/sub/");
        let dir_path = path_for_node(&parsed, dir).unwrap();
        assert!(
            ModelEditing::reparent_file_path(
                ModelFormat::QModel,
                &moved_dir,
                &dir_path,
                "other/sub/"
            )
            .is_err()
        );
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
    fn qmodel_add_class_members_statechart_substate_and_transition() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow"/>
</package>
</model>
"#;
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let package = named_node_q(&doc, "package", "Demo");
        let package_path = path_for_node(&parsed, package).unwrap();
        let class = named_node_q(&doc, "class", "Flow");
        let class_path = path_for_node(&parsed, class).unwrap();

        let with_class = ModelEditing::apply_action(
            ModelFormat::QModel,
            text,
            &package_path,
            ElementAction::AddClass,
        )
        .unwrap();
        assert!(with_class.contains("<class name=\"NewClass\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_class);

        let package_attr = ModelEditing::apply_action(
            ModelFormat::QModel,
            text,
            &package_path,
            ElementAction::AddAttribute,
        )
        .unwrap();
        assert!(package_attr.contains("<attribute name=\"NewAttribute\" type=\"uint8_t\"/>"));
        assert_valid_model(ModelFormat::QModel, &package_attr);

        let package_op = ModelEditing::apply_action(
            ModelFormat::QModel,
            text,
            &package_path,
            ElementAction::AddOperation,
        )
        .unwrap();
        assert!(package_op.contains("<operation name=\"NewOperation\" type=\"void\"/>"));
        assert_valid_model(ModelFormat::QModel, &package_op);

        let with_attr = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_class,
            &class_path,
            ElementAction::AddAttribute,
        )
        .unwrap();
        assert!(with_attr.contains("<attribute name=\"NewAttribute\" type=\"uint8_t\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_attr);

        let with_op = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_attr,
            &class_path,
            ElementAction::AddOperation,
        )
        .unwrap();
        assert!(with_op.contains("<operation name=\"NewOperation\" type=\"void\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_op);

        let with_sc = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_op,
            &class_path,
            ElementAction::AddStatechart,
        )
        .unwrap();
        assert!(with_sc.contains("<statechart evt=\"NewEvent\">"));
        assert!(with_sc.contains("<initial target=\"NewState\"/>"));
        assert!(with_sc.contains("<state name=\"NewState\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_sc);

        let parsed_sc = ModelCore::parse(ModelFormat::QModel, &with_sc).unwrap();
        let doc_sc = match &parsed_sc {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let flow_sc = named_node_q(doc_sc, "class", "Flow");
        let flow_sc_path = path_for_node(&parsed_sc, flow_sc).unwrap();
        let statechart = named_node_q_tag(doc_sc, "statechart");
        assert_eq!(qmodel_core::xml::kids(doc_sc, statechart, "initial").len(), 1);
        assert_eq!(qmodel_core::xml::kids(doc_sc, statechart, "state").len(), 1);
        let state = named_node_q(doc_sc, "state", "NewState");
        let state_path = path_for_node(&parsed_sc, state).unwrap();

        let duplicate_sc = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_sc,
            &flow_sc_path,
            ElementAction::AddStatechart,
        )
        .unwrap_err();
        assert!(
            duplicate_sc.message.contains("already has a statechart"),
            "{duplicate_sc}"
        );

        let with_substate = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_sc,
            &state_path,
            ElementAction::AddState,
        )
        .unwrap();
        assert!(with_substate.contains("<state name=\"NewState2\" super=\"NewState\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_substate);

        let with_tran = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_substate,
            &state_path,
            ElementAction::AddTransition,
        )
        .unwrap();
        assert!(with_tran.contains("<tran trig=\"NewEvent\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_tran);

        let with_tran2 = ModelEditing::apply_action(
            ModelFormat::QModel,
            &with_tran,
            &state_path,
            ElementAction::AddTransition,
        )
        .unwrap();
        assert!(with_tran2.contains("<tran trig=\"NewEvent2\"/>"));
        assert_valid_model(ModelFormat::QModel, &with_tran2);

        let parsed_sub = ModelCore::parse(ModelFormat::QModel, &with_substate).unwrap();
        let doc_sub = match &parsed_sub {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let statechart_sub = named_node_q_tag(doc_sub, "statechart");
        let state_names: Vec<_> = qmodel_core::xml::kids(doc_sub, statechart_sub, "state")
            .into_iter()
            .filter_map(|s| qmodel_core::xml::attr(doc_sub, s, "name"))
            .collect();
        assert_eq!(state_names, vec!["NewState", "NewState2"]);

        for action in [
            ElementAction::AddSubsystem,
            ElementAction::AddComponent,
            ElementAction::AddInterface,
        ] {
            let error = ModelEditing::apply_action(
                ModelFormat::QModel,
                text,
                &package_path,
                action,
            )
            .unwrap_err();
            assert!(error.message.contains("umodel"), "{error}");
        }
    }

    #[test]
    fn umodel_relation_actions_add_unbound_relations_without_target() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
        <interface name="IContract" role="provides"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc,
            _ => unreachable!(),
        };
        let package = named_node_u(doc, "package", "App");
        let package_path = path_for_node(&parsed, package).unwrap();
        let component = named_node_u(doc, "component", "Window");
        let component_path = path_for_node(&parsed, component).unwrap();
        let interface = named_node_u(doc, "interface", "IContract");
        let interface_path = path_for_node(&parsed, interface).unwrap();

        let with_dep = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &package_path,
            ElementAction::AddDependency,
        )
        .unwrap();
        assert!(with_dep.contains("<dependency/>"));
        assert!(!with_dep.contains("<dependency to="));
        assert_valid_model(ModelFormat::UModel, &with_dep);

        let interface_dep = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &interface_path,
            ElementAction::AddDependency,
        )
        .unwrap();
        assert!(interface_dep.contains("<dependency/>"));
        assert_valid_model(ModelFormat::UModel, &interface_dep);

        let with_realize = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_dep,
            &component_path,
            ElementAction::AddRealize,
        )
        .unwrap();
        assert!(with_realize.contains("<realize/>"));
        assert!(!with_realize.contains("<realize to="));
        assert_valid_model(ModelFormat::UModel, &with_realize);

        for owner in [&package_path, &interface_path] {
            let error = ModelEditing::apply_action(
                ModelFormat::UModel,
                text,
                owner,
                ElementAction::AddRealize,
            )
            .unwrap_err();
            assert!(
                error.message.contains("subsystem or component"),
                "{error}"
            );
        }
    }

    #[test]
    fn umodel_unbound_relation_target_edit_lists_legal_targets_and_clears() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window">
            <interface name="IContract" role="provides"/>
            <dependency label="calls"/>
        </component>
        <component name="Panel"/>
        <subsystem name="Core"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        assert_valid_model(ModelFormat::UModel, text);

        let relation = (0..doc.nodes.len())
            .find(|&i| doc.nodes[i].tag == "dependency")
            .unwrap();
        let relation_path = path_for_node(&parsed, relation).unwrap();
        let target = editable_fields(&parsed, relation)
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::Attribute("to"))
            .expect("relation target edit");
        assert_eq!(target.label, "Target");
        assert_eq!(target.value, "(none)");
        assert!(!target.multiline);
        assert_eq!(
            target.control,
            InspectorEditControl::Select(vec![
                "(none)".into(),
                "App::Window::IContract".into(),
                "App::Panel".into(),
                "App::Core".into(),
            ])
        );
        assert!(!target.value.is_empty());

        let assigned = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: relation_path.clone(),
                target: ModelEditKind::Attribute("to"),
                value: "App::Panel".into(),
            },
        )
        .unwrap();
        assert!(assigned.contains("<dependency to=\"App::Panel\" label=\"calls\"/>"));
        assert_valid_model(ModelFormat::UModel, &assigned);

        let parsed_assigned = ModelCore::parse(ModelFormat::UModel, &assigned).unwrap();
        let doc_assigned = match &parsed_assigned {
            crate::application::model_core::ParsedModel::UModel(doc) => doc,
            _ => unreachable!(),
        };
        let assigned_relation = (0..doc_assigned.nodes.len())
            .find(|&i| doc_assigned.nodes[i].tag == "dependency")
            .unwrap();
        let assigned_target = editable_fields(&parsed_assigned, assigned_relation)
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::Attribute("to"))
            .expect("assigned target edit");
        assert_eq!(assigned_target.value, "App::Panel");

        // A component may depend on an interface nested inside itself.
        let own_interface = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: relation_path.clone(),
                target: ModelEditKind::Attribute("to"),
                value: "App::Window::IContract".into(),
            },
        )
        .unwrap();
        assert!(own_interface.contains("<dependency to=\"App::Window::IContract\""));

        for invalid in ["App::Window", "App", "App::Missing"] {
            let error = ModelEditing::apply(
                ModelFormat::UModel,
                &assigned,
                &ModelEditSpec {
                    path: relation_path.clone(),
                    target: ModelEditKind::Attribute("to"),
                    value: invalid.into(),
                },
            )
            .unwrap_err();
            assert!(
                error.message.contains(invalid),
                "invalid target {invalid}: {error}"
            );
        }

        let cleared = ModelEditing::apply(
            ModelFormat::UModel,
            &assigned,
            &ModelEditSpec {
                path: relation_path,
                target: ModelEditKind::Attribute("to"),
                value: "(none)".into(),
            },
        )
        .unwrap();
        assert!(cleared.contains("<dependency label=\"calls\"/>"));
        assert!(!cleared.contains("to="));
        assert_valid_model(ModelFormat::UModel, &cleared);
    }

    #[test]
    fn umodel_relation_kind_edit_converts_dependency_and_realize() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Provider">
            <dependency to="App::IContract" label="uses"/>
        </component>
        <interface name="IContract" role="provides"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc,
            _ => unreachable!(),
        };
        let relation = (0..doc.nodes.len())
            .find(|&i| doc.nodes[i].tag == "dependency")
            .unwrap();
        let relation_path = path_for_node(&parsed, relation).unwrap();
        let kind = editable_fields(&parsed, relation)
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::RelationKind)
            .expect("relation inspector kind edit");
        assert_eq!(kind.label, "Kind");
        assert_eq!(kind.value, "dependency");
        assert_eq!(
            kind.control,
            InspectorEditControl::Select(vec!["dependency".into(), "realize".into()])
        );

        let converted = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: relation_path.clone(),
                target: ModelEditKind::RelationKind,
                value: "realize".into(),
            },
        )
        .unwrap();
        assert!(converted.contains("<realize to=\"App::IContract\" label=\"uses\"/>"));
        assert_valid_model(ModelFormat::UModel, &converted);

        let parsed_realize = ModelCore::parse(ModelFormat::UModel, &converted).unwrap();
        let doc_realize = match &parsed_realize {
            crate::application::model_core::ParsedModel::UModel(doc) => doc,
            _ => unreachable!(),
        };
        let realize = (0..doc_realize.nodes.len())
            .find(|&i| doc_realize.nodes[i].tag == "realize")
            .unwrap();
        let realize_path = path_for_node(&parsed_realize, realize).unwrap();
        let back_to_dependency = ModelEditing::apply(
            ModelFormat::UModel,
            &converted,
            &ModelEditSpec {
                path: realize_path,
                target: ModelEditKind::RelationKind,
                value: "dependency".into(),
            },
        )
        .unwrap();
        assert!(back_to_dependency.contains("<dependency to=\"App::IContract\" label=\"uses\"/>"));
        assert_valid_model(ModelFormat::UModel, &back_to_dependency);
    }

    #[test]
    fn umodel_relation_kind_edit_blocks_illegal_conversions() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <dependency to="App::IContract" label="pkg"/>
        <component name="Provider">
            <dependency to="App::Consumer" label="component target"/>
            <dependency to="App::IContract" label="interface target"/>
            <dependency label="unbound"/>
        </component>
        <interface name="IUser" role="provides">
            <dependency to="App::IContract" label="interface owner"/>
        </interface>
        <interface name="IContract" role="provides"/>
        <component name="Consumer"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        assert_valid_model(ModelFormat::UModel, text);
        let relation_named = |label: &str| {
            (0..doc.nodes.len())
                .find(|&i| {
                    doc.nodes[i].tag == "dependency"
                        && umodel_core::xml::attr(&doc, i, "label") == Some(label)
                })
                .unwrap()
        };
        let kind_options = |label: &str| {
            let node = relation_named(label);
            let edit = editable_fields(&parsed, node)
                .into_iter()
                .find(|edit| edit.target == ModelEditKind::RelationKind)
                .expect("relation kind edit");
            match edit.control {
                InspectorEditControl::Select(options) => options,
                InspectorEditControl::Text => panic!("relation kind must use Select"),
            }
        };
        let convert = |label: &str, target: &str| {
            ModelEditing::apply(
                ModelFormat::UModel,
                text,
                &ModelEditSpec {
                    path: path_for_node(&parsed, relation_named(label)).unwrap(),
                    target: ModelEditKind::RelationKind,
                    value: target.into(),
                },
            )
        };

        for (label, reason) in [
            ("component target", "Consumer"),
            ("pkg", "package"),
            ("interface owner", "interface"),
        ] {
            assert_eq!(kind_options(label), vec!["dependency".to_string()]);
            let error = convert(label, "realize").unwrap_err();
            assert!(error.message.contains(reason), "{label}: {error}");
        }

        for label in ["interface target", "unbound"] {
            assert_eq!(
                kind_options(label),
                vec!["dependency".to_string(), "realize".to_string()]
            );
        }
        let converted = convert("unbound", "realize").unwrap();
        assert!(converted.contains("<realize label=\"unbound\"/>"));
        assert_valid_model(ModelFormat::UModel, &converted);
    }

    #[test]
    fn umodel_realize_target_restricted_to_interfaces_and_unbound_options() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Provider">
            <realize label="implements"/>
        </component>
        <component name="Panel"/>
        <subsystem name="Core"/>
        <interface name="IContract" role="provides"/>
        <interface name="IOther" role="provides"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        assert_valid_model(ModelFormat::UModel, text);
        let realize = (0..doc.nodes.len())
            .find(|&i| doc.nodes[i].tag == "realize")
            .unwrap();
        let realize_path = path_for_node(&parsed, realize).unwrap();
        let target = editable_fields(&parsed, realize)
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::Attribute("to"))
            .expect("realize target edit");
        assert_eq!(target.value, "(none)");
        assert_eq!(
            target.control,
            InspectorEditControl::Select(vec![
                "(none)".into(),
                "App::IContract".into(),
                "App::IOther".into(),
            ])
        );

        for invalid in ["App::Panel", "App::Core", "App::Provider", "App::Missing"] {
            let error = ModelEditing::apply(
                ModelFormat::UModel,
                text,
                &ModelEditSpec {
                    path: realize_path.clone(),
                    target: ModelEditKind::Attribute("to"),
                    value: invalid.into(),
                },
            )
            .unwrap_err();
            assert!(
                error.message.contains(invalid) && error.message.contains("realize target"),
                "invalid realize target {invalid}: {error}"
            );
        }

        let assigned = ModelEditing::apply(
            ModelFormat::UModel,
            text,
            &ModelEditSpec {
                path: realize_path.clone(),
                target: ModelEditKind::Attribute("to"),
                value: "App::IContract".into(),
            },
        )
        .unwrap();
        assert!(assigned.contains("<realize to=\"App::IContract\" label=\"implements\"/>"));
        assert_valid_model(ModelFormat::UModel, &assigned);

        let invalid_assigned = ModelEditing::apply(
            ModelFormat::UModel,
            &assigned,
            &ModelEditSpec {
                path: realize_path.clone(),
                target: ModelEditKind::Attribute("to"),
                value: "App::Panel".into(),
            },
        )
        .unwrap_err();
        assert!(
            invalid_assigned.message.contains("realize target"),
            "{invalid_assigned}"
        );

        let cleared = ModelEditing::apply(
            ModelFormat::UModel,
            &assigned,
            &ModelEditSpec {
                path: realize_path,
                target: ModelEditKind::Attribute("to"),
                value: "(none)".into(),
            },
        )
        .unwrap();
        assert!(cleared.contains("<realize label=\"implements\"/>"));
        assert!(!cleared.contains("to="));
        assert_valid_model(ModelFormat::UModel, &cleared);
    }

    #[test]
    fn umodel_add_actions_and_delete_produce_valid_models() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <interface name="IContract" role="provides"/>
        <component name="Window">
            <dependency to="App::IContract" label="lends"/>
        </component>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let package = named_node_u(&doc, "package", "App");
        let package_path = path_for_node(&parsed, package).unwrap();
        let interface = named_node_u(&doc, "interface", "IContract");
        let interface_path = path_for_node(&parsed, interface).unwrap();
        let component = named_node_u(&doc, "component", "Window");
        let component_path = path_for_node(&parsed, component).unwrap();
        let dependency = (0..doc.nodes.len())
            .find(|&i| doc.nodes[i].tag == "dependency")
            .unwrap();
        let dependency_path = path_for_node(&parsed, dependency).unwrap();

        let with_pkg = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &package_path,
            ElementAction::AddPackage,
        )
        .unwrap();
        assert!(with_pkg.contains("<package name=\"NewPackage\"/>"));
        assert_valid_model(ModelFormat::UModel, &with_pkg);

        let with_sub = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_pkg,
            &package_path,
            ElementAction::AddSubsystem,
        )
        .unwrap();
        assert!(with_sub.contains("<subsystem name=\"NewSubsystem\"/>"));
        assert_valid_model(ModelFormat::UModel, &with_sub);

        let with_comp = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_sub,
            &package_path,
            ElementAction::AddComponent,
        )
        .unwrap();
        assert!(with_comp.contains("<component name=\"NewComponent\"/>"));
        assert_valid_model(ModelFormat::UModel, &with_comp);

        let with_iface = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_comp,
            &package_path,
            ElementAction::AddInterface,
        )
        .unwrap();
        assert!(with_iface.contains("<interface name=\"NewInterface\" role=\"provides\"/>"));
        assert_valid_model(ModelFormat::UModel, &with_iface);

        let with_attr = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_iface,
            &interface_path,
            ElementAction::AddAttribute,
        )
        .unwrap();
        assert!(with_attr.contains("<attribute name=\"NewAttribute\" type=\"u32\"/>"));
        assert_valid_model(ModelFormat::UModel, &with_attr);

        let with_op = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_attr,
            &interface_path,
            ElementAction::AddOperation,
        )
        .unwrap();
        assert!(with_op.contains("<operation name=\"NewOperation\" type=\"void\"/>"));
        assert_valid_model(ModelFormat::UModel, &with_op);

        let parsed_final = ModelCore::parse(ModelFormat::UModel, &with_op).unwrap();
        let doc_final = match &parsed_final {
            crate::application::model_core::ParsedModel::UModel(doc) => doc,
            _ => unreachable!(),
        };
        let new_iface = named_node_u(doc_final, "interface", "NewInterface");
        assert_eq!(
            umodel_core::xml::attr(doc_final, new_iface, "role"),
            Some("provides")
        );
        let new_attr = named_node_u(doc_final, "attribute", "NewAttribute");
        assert_eq!(
            umodel_core::xml::attr(doc_final, new_attr, "type"),
            Some("u32")
        );
        let new_op = named_node_u(doc_final, "operation", "NewOperation");
        assert_eq!(
            umodel_core::xml::attr(doc_final, new_op, "type"),
            Some("void")
        );
        named_node_u(doc_final, "package", "NewPackage");
        named_node_u(doc_final, "subsystem", "NewSubsystem");
        named_node_u(doc_final, "component", "NewComponent");

        let without_dep = ModelEditing::apply_action(
            ModelFormat::UModel,
            &with_op,
            &dependency_path,
            ElementAction::Delete,
        )
        .unwrap();
        assert!(!without_dep.contains("<dependency"));
        assert_valid_model(ModelFormat::UModel, &without_dep);

        let without_window = ModelEditing::apply_action(
            ModelFormat::UModel,
            &without_dep,
            &component_path,
            ElementAction::Delete,
        )
        .unwrap();
        assert!(!without_window.contains("Window"));
        assert_valid_model(ModelFormat::UModel, &without_window);

        let root_delete = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &[],
            ElementAction::Delete,
        )
        .unwrap_err();
        assert!(root_delete.message.contains("root"), "{root_delete}");

        let bad_subsystem = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &component_path,
            ElementAction::AddSubsystem,
        )
        .unwrap_err();
        assert!(
            bad_subsystem.message.contains("package or subsystem"),
            "{bad_subsystem}"
        );
        let bad_attribute = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &component_path,
            ElementAction::AddAttribute,
        )
        .unwrap_err();
        assert!(
            bad_attribute.message.contains("interface"),
            "{bad_attribute}"
        );
        let bad_package = ModelEditing::apply_action(
            ModelFormat::UModel,
            text,
            &[],
            ElementAction::AddPackage,
        )
        .unwrap_err();
        assert!(bad_package.message.contains("package"), "{bad_package}");

        for action in [
            ElementAction::AddDirectory,
            ElementAction::AddFile,
            ElementAction::AddClass,
            ElementAction::AddStatechart,
            ElementAction::AddState,
            ElementAction::AddTransition,
            ElementAction::AddPeerState,
        ] {
            let error = ModelEditing::apply_action(
                ModelFormat::UModel,
                text,
                &package_path,
                action,
            )
            .unwrap_err();
            assert!(error.message.contains("qmodel"), "{error}");
        }
    }

    #[test]
    fn inspector_name_and_file_path_fields_and_duplicate_rejection() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<file path="src/a.rs"/>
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
        let name_edit = |node: usize, label: &str| {
            editable_fields(&parsed, node)
                .into_iter()
                .find(|edit| edit.label == label)
                .unwrap()
        };
        let package = named_node_q(&doc, "package", "Demo");
        let package_edits = editable_fields(&parsed, package);
        assert_eq!(package_edits[0].label, "Name");
        assert_eq!(package_edits[0].target, ModelEditKind::Attribute("name"));
        assert_eq!(package_edits[0].value, "Demo");
        let class = named_node_q(&doc, "class", "Flow");
        let class_edits = editable_fields(&parsed, class);
        assert_eq!(class_edits[0].label, "Name");
        assert_eq!(class_edits[0].target, ModelEditKind::Attribute("name"));
        assert_eq!(class_edits[0].value, "Flow");
        let class_visibility = class_edits
            .iter()
            .find(|edit| edit.label == "Visibility")
            .expect("class must expose Visibility");
        assert_eq!(class_visibility.value, "public");
        assert!(matches!(
            &class_visibility.control,
            InspectorEditControl::Select(options) if options == &vec!["public".to_string(), "private".to_string()]
        ));
        let operation = named_node_q(&doc, "operation", "run");
        let operation_edits = editable_fields(&parsed, operation);
        let receiver = operation_edits
            .iter()
            .find(|edit| edit.label == "Receiver")
            .expect("class operation must expose Receiver");
        assert_eq!(receiver.value, "ref_mut");
        assert_eq!(receiver.target, ModelEditKind::Attribute("receiver"));
        assert!(matches!(
            &receiver.control,
            InspectorEditControl::Select(options)
                if options == &vec![
                    "ref_mut".to_string(),
                    "ref".to_string(),
                    "value".to_string(),
                    "none".to_string()
                ]
        ));
        let code_index = operation_edits
            .iter()
            .position(|edit| edit.label == "Code")
            .expect("operation must expose Code");
        let doc_index = operation_edits
            .iter()
            .position(|edit| edit.label == "Doc")
            .expect("operation must expose Doc");
        assert!(
            code_index < doc_index,
            "operation Code must render above Doc: {:?}",
            operation_edits
                .iter()
                .map(|edit| edit.label.as_str())
                .collect::<Vec<_>>()
        );
        let attribute = named_node_q(&doc, "attribute", "mode");
        let attr_edits = editable_fields(&parsed, attribute);
        assert_eq!(attr_edits[0].label, "Name");
        assert_eq!(attr_edits[0].target, ModelEditKind::Attribute("name"));
        assert_eq!(attr_edits[0].value, "mode");
        let state = named_node_q(&doc, "state", "idle");
        let state_edits = editable_fields(&parsed, state);
        assert_eq!(state_edits[0].label, "Name");
        assert_eq!(state_edits[0].target, ModelEditKind::Attribute("name"));
        assert_eq!(state_edits[0].value, "idle");
        let statechart = named_node_q_tag(&doc, "statechart");
        assert!(!editable_fields(&parsed, statechart)
            .iter()
            .any(|edit| edit.label == "Name"));
        let operation = named_node_q(&doc, "operation", "run");
        assert_eq!(name_edit(operation, "Name").value, "run");
        let operation_path = path_for_node(&parsed, operation).unwrap();
        let with_receiver = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: operation_path.clone(),
                target: ModelEditKind::Attribute("receiver"),
                value: "none".into(),
            },
        )
        .unwrap();
        assert!(
            with_receiver.contains(r#"<operation name="run" type="void" receiver="none"/>"#),
            "{with_receiver}"
        );
        let bad_receiver = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: operation_path,
                target: ModelEditKind::Attribute("receiver"),
                value: "self".into(),
            },
        )
        .unwrap_err();
        assert!(bad_receiver.message.contains("receiver must be"), "{bad_receiver}");
        let legacy_modifier = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(
                    &ModelCore::parse(ModelFormat::QModel, text).unwrap(),
                    operation,
                )
                .unwrap(),
                target: ModelEditKind::Attribute("modifiers"),
                value: "static".into(),
            },
        )
        .unwrap_err();
        assert!(
            legacy_modifier.message.contains("use receiver attribute"),
            "{legacy_modifier}"
        );

        let file = named_node_q_file(&doc, "src/a.rs");
        let file_path = path_for_node(&parsed, file).unwrap();
        let file_edits = editable_fields(&parsed, file);
        assert_eq!(file_edits.len(), 1);
        assert_eq!(file_edits[0].label, "Path");
        assert_eq!(file_edits[0].target, ModelEditKind::Attribute("path"));
        assert_eq!(file_edits[0].value, "src/a.rs");
        assert!(!file_edits[0].multiline);
        assert_eq!(file_edits[0].control, InspectorEditControl::Text);

        let renamed_dir = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: file_path,
                target: ModelEditKind::Attribute("path"),
                value: "src/dir/".into(),
            },
        )
        .unwrap();
        assert!(renamed_dir.contains("<file path=\"src/dir/\"/>"));
        assert_valid_model(ModelFormat::QModel, &renamed_dir);
        let parsed_dir = ModelCore::parse(ModelFormat::QModel, &renamed_dir).unwrap();
        let doc_dir = match &parsed_dir {
            crate::application::model_core::ParsedModel::QModel(doc) => doc,
            _ => unreachable!(),
        };
        let dir = named_node_q_file(doc_dir, "src/dir/");
        let dir_path = path_for_node(&parsed_dir, dir).unwrap();
        let renamed_file = ModelEditing::apply(
            ModelFormat::QModel,
            &renamed_dir,
            &ModelEditSpec {
                path: dir_path,
                target: ModelEditKind::Attribute("path"),
                value: "src/dir.rs".into(),
            },
        )
        .unwrap();
        assert!(renamed_file.contains("<file path=\"src/dir.rs\"/>"));
        assert_valid_model(ModelFormat::QModel, &renamed_file);

        let duplicate_text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<file path="a.rs"/>
<file path="b.rs"/>
</model>
"#;
        let parsed_dup = ModelCore::parse(ModelFormat::QModel, duplicate_text).unwrap();
        let doc_dup = match &parsed_dup {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let a_file = named_node_q_file(&doc_dup, "a.rs");
        let a_path = path_for_node(&parsed_dup, a_file).unwrap();
        let duplicate_error = ModelEditing::apply(
            ModelFormat::QModel,
            duplicate_text,
            &ModelEditSpec {
                path: a_path,
                target: ModelEditKind::Attribute("path"),
                value: "b.rs".into(),
            },
        )
        .unwrap_err();
        assert!(
            duplicate_error.message.contains("exists: b.rs"),
            "{duplicate_error}"
        );

        let umodel_text = r#"<?xml version="1.0" encoding="UTF-8"?>
<umodel format="umodel-1">
    <package name="App">
        <interface name="IContract" role="provides">
            <attribute name="id" type="u32"/>
        </interface>
    </package>
</umodel>
"#;
        let parsed_u = ModelCore::parse(ModelFormat::UModel, umodel_text).unwrap();
        let doc_u = match &parsed_u {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let u_package = named_node_u(&doc_u, "package", "App");
        let u_package_edits = editable_fields(&parsed_u, u_package);
        assert_eq!(u_package_edits[0].label, "Name");
        assert_eq!(u_package_edits[0].target, ModelEditKind::Attribute("name"));
        assert_eq!(u_package_edits[0].value, "App");
        let u_interface = named_node_u(&doc_u, "interface", "IContract");
        let u_interface_edits = editable_fields(&parsed_u, u_interface);
        assert_eq!(u_interface_edits[0].label, "Name");
        assert_eq!(
            u_interface_edits[0].target,
            ModelEditKind::Attribute("name")
        );
        assert_eq!(u_interface_edits[0].value, "IContract");
        let u_attribute = named_node_u(&doc_u, "attribute", "id");
        let u_attribute_edits = editable_fields(&parsed_u, u_attribute);
        assert_eq!(u_attribute_edits[0].label, "Name");
        assert_eq!(u_attribute_edits[0].target, ModelEditKind::Attribute("name"));
        assert_eq!(u_attribute_edits[0].value, "id");
    }

    #[test]
    fn umodel_sibling_move_swaps_same_tag_siblings() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<umodel format="umodel-1">
    <package name="App">
        <component name="First"/>
        <interface name="Marker" role="provides"/>
        <component name="Second"/>
        <component name="Third"/>
    </package>
</umodel>
"#;
        let parsed = ModelCore::parse(ModelFormat::UModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let first = named_node_u(&doc, "component", "First");
        let first_path = path_for_node(&parsed, first).unwrap();
        let third = named_node_u(&doc, "component", "Third");
        let third_path = path_for_node(&parsed, third).unwrap();
        let package = named_node_u(&doc, "package", "App");
        let package_path = path_for_node(&parsed, package).unwrap();

        assert!(ModelEditing::can_move_sibling(
            ModelFormat::UModel,
            text,
            &first_path,
            1
        ));
        assert!(!ModelEditing::can_move_sibling(
            ModelFormat::UModel,
            text,
            &first_path,
            -1
        ));
        assert!(!ModelEditing::can_move_sibling(
            ModelFormat::UModel,
            text,
            &third_path,
            1
        ));
        assert!(!ModelEditing::can_move_sibling(
            ModelFormat::UModel,
            text,
            &package_path,
            1
        ));
        assert!(!ModelEditing::can_move_sibling(ModelFormat::UModel, text, &[], 1));

        let moved =
            ModelEditing::move_sibling(ModelFormat::UModel, text, &first_path, 1).unwrap();
        assert_valid_model(ModelFormat::UModel, &moved);
        let second_pos = moved.find("name=\"Second\"").unwrap();
        let marker_pos = moved.find("name=\"Marker\"").unwrap();
        let first_pos = moved.find("name=\"First\"").unwrap();
        let third_pos = moved.find("name=\"Third\"").unwrap();
        assert!(second_pos < marker_pos && marker_pos < first_pos && first_pos < third_pos);

        let parsed_moved = ModelCore::parse(ModelFormat::UModel, &moved).unwrap();
        let doc_moved = match &parsed_moved {
            crate::application::model_core::ParsedModel::UModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let moved_first = named_node_u(&doc_moved, "component", "First");
        let moved_first_path = path_for_node(&parsed_moved, moved_first).unwrap();
        let moved_back =
            ModelEditing::move_sibling(ModelFormat::UModel, &moved, &moved_first_path, -1)
                .unwrap();
        assert_valid_model(ModelFormat::UModel, &moved_back);
        let first_pos = moved_back.find("name=\"First\"").unwrap();
        let second_pos = moved_back.find("name=\"Second\"").unwrap();
        assert!(first_pos < second_pos);

        let moved_up =
            ModelEditing::move_sibling(ModelFormat::UModel, text, &third_path, -1).unwrap();
        assert_valid_model(ModelFormat::UModel, &moved_up);
        assert!(moved_up.find("name=\"Third\"").unwrap() < moved_up.find("name=\"Second\"").unwrap());

        assert_eq!(
            ModelEditing::move_sibling(ModelFormat::UModel, text, &first_path, -1).unwrap(),
            text
        );
        assert_eq!(
            ModelEditing::move_sibling(ModelFormat::UModel, text, &third_path, 1).unwrap(),
            text
        );
        assert_eq!(
            ModelEditing::move_sibling(ModelFormat::UModel, text, &package_path, -1).unwrap(),
            text
        );
        assert_eq!(
            ModelEditing::move_sibling(ModelFormat::UModel, text, &[], 1).unwrap(),
            text
        );
        assert_eq!(
            ModelEditing::move_sibling(ModelFormat::UModel, text, &first_path, 0).unwrap(),
            text
        );
    }

    #[test]
    fn qmodel_transition_trigger_is_editable_above_target() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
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
        let parsed = ModelCore::parse(ModelFormat::QModel, text).unwrap();
        let doc = match &parsed {
            crate::application::model_core::ParsedModel::QModel(doc) => doc.clone(),
            _ => unreachable!(),
        };
        let tran = named_node_q_tag(&doc, "tran");
        let edits = editable_fields(&parsed, tran);
        let trigger_pos = edits
            .iter()
            .position(|edit| edit.label == "Trigger")
            .expect("Trigger field");
        let target_pos = edits
            .iter()
            .position(|edit| edit.target == ModelEditKind::Target)
            .expect("Target field");
        assert!(trigger_pos < target_pos);
        assert_eq!(edits[trigger_pos].target, ModelEditKind::Attribute("trig"));
        assert_eq!(edits[trigger_pos].value, "START");

        let updated = ModelEditing::apply(
            ModelFormat::QModel,
            text,
            &ModelEditSpec {
                path: path_for_node(&parsed, tran).unwrap(),
                target: ModelEditKind::Attribute("trig"),
                value: "STOP".into(),
            },
        )
        .unwrap();
        assert!(updated.contains("<tran trig=\"STOP\" target=\"running\"/>"));
        assert_valid_model(ModelFormat::QModel, &updated);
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
