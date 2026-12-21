use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, WindowExt as _, v_flex};
use gpui_kit::*;
use qmodel_core::check;
use qmodel_core::codegen;
use qmodel_core::layout;
use qmodel_core::ops;
use qmodel_core::xml::{self, Doc, Problem, Severity};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const DEFAULT_LANGUAGE: &str = "Rust";

use crate::components::explorer_pane::{
    ExplorerContent, ExplorerEvent, ExplorerPane, NodeKind, TreeNode,
};
use crate::components::inspector_pane::{
    InspectorEvent, InspectorOp, InspectorPane, SelectionInfo,
};
use crate::components::status_bar::StatusBar;
use crate::components::toolbar::{Toolbar, ToolbarEvent, ToolbarProps};
use crate::components::uml_diagram_pane::UmlAction;
use crate::components::window_space::{WindowSpace, WindowSpaceEvent};
use crate::machines::shell_flow::{ShellEffect, ShellEvt, ShellFlow};
use umodel_core::layout as um_layout;
use umodel_core::xml as um_xml;

enum SelectionAfter {
    Keep,
    Clear,
    Find {
        tag: String,
        name: String,
        cls: Option<String>,
    },
    Exact(Option<String>),
}

struct OpenDoc {
    name: String,
    path: PathBuf,
    path_display: String,
    text: String,
    doc: Doc,
    problems: Vec<Problem>,
    folded: HashSet<String>,
    language: String,
    undo_stack: Vec<String>,
    redo_stack: Vec<String>,
}

impl OpenDoc {
    fn reparse(&mut self) {
        if let Ok(doc) = xml::parse(&self.text) {
            self.doc = doc;
            self.problems = check::check(&self.text);
        }
    }

    fn file_paths(&self) -> Vec<String> {
        xml::kids(&self.doc, self.doc.root, "file")
            .into_iter()
            .filter_map(|f| xml::attr(&self.doc, f, "path").map(String::from))
            .collect()
    }

    fn template_for(&self, path: &str) -> Option<String> {
        xml::kids(&self.doc, self.doc.root, "file")
            .into_iter()
            .find(|&f| xml::attr(&self.doc, f, "path") == Some(path))
            .map(|f| xml::block_text(&self.doc, f, "text").unwrap_or_default())
    }

    fn first_error(&self) -> Option<String> {
        self.problems
            .iter()
            .find(|p| p.sev == Severity::Error)
            .map(|p| format!("line {}: {}", p.line, p.msg))
    }
}

struct UModelOpen {
    name: String,
    path: PathBuf,
    #[allow(dead_code)]
    path_display: String,
    text: String,
    doc: um_xml::Doc,
    problems: Vec<um_xml::Problem>,
    folded: HashSet<String>,
}

impl UModelOpen {
    fn first_error(&self) -> Option<String> {
        self.problems
            .iter()
            .find(|p| p.sev == um_xml::Severity::Error)
            .map(|p| format!("line {}: {}", p.line, p.msg))
    }
}

pub struct Workspace {
    shell: ShellFlow,
    doc: Option<OpenDoc>,
    umodel: Option<UModelOpen>,
    selection: Option<String>,
    status: String,
    error: Option<String>,
    toolbar: Entity<Toolbar>,
    explorer: Entity<ExplorerPane>,
    window_space: Entity<WindowSpace>,
    inspector: Entity<InspectorPane>,
    status_bar: Entity<StatusBar>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

fn dialog_cancel(window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Cancel), cx);
}

fn dialog_confirm(window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
}

fn new_model_template() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\" codegen=\"Rust\"/>\n"
        .to_string()
}

fn new_umodel_template() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\n<umodel format=\"umodel-1\"/>\n".to_string()
}

fn model_file_name(raw: &str, is_umodel: bool) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\\') {
        return Err("file name must be non-empty and use '/' separators".to_string());
    }
    let ext = if is_umodel { ".umodel" } else { ".qmodel" };
    let stem = raw
        .strip_suffix(".qmodel")
        .or_else(|| raw.strip_suffix(".umodel"))
        .unwrap_or(raw);
    if stem.is_empty() {
        return Err("file name must be non-empty and use '/' separators".to_string());
    }
    Ok(format!("{}{}", stem, ext))
}

struct SmInfo {
    id: String,
    class_node: usize,
    statechart_node: usize,
    title: String,
}

fn sm_title(doc: &Doc, class_node: usize, statechart_node: usize) -> String {
    let class_name = xml::attr(doc, class_node, "name").unwrap_or("?");
    match xml::attr(doc, statechart_node, "evt")
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        Some(evt) => format!("SM — {} ({})", class_name, evt),
        None => format!("SM — {}", class_name),
    }
}

/// All state machines (`<statechart>` children) in document order.
fn sm_infos(doc: &Doc) -> Vec<SmInfo> {
    let mut out = Vec::new();
    for c in 0..doc.nodes.len() {
        if doc.nodes[c].tag != "class" {
            continue;
        }
        if let Some(sc) = xml::kids(doc, c, "statechart").into_iter().next() {
            out.push(SmInfo {
                id: layout::node_key(doc, sc),
                class_node: c,
                statechart_node: sc,
                title: sm_title(doc, c, sc),
            });
        }
    }
    out
}

/// Find the enclosing `<statechart>` for a node and return its SM window id and title.
fn sm_info_for_node(doc: &Doc, node: usize) -> Option<(String, String)> {
    let mut cur = Some(node);
    while let Some(i) = cur {
        if doc.nodes[i].tag == "statechart" {
            let mut cls = Some(i);
            while let Some(ci) = cls {
                if doc.nodes[ci].tag == "class" {
                    let first = xml::kids(doc, ci, "statechart").into_iter().next();
                    if first == Some(i) {
                        return Some((layout::node_key(doc, i), sm_title(doc, ci, i)));
                    }
                    return None;
                }
                cls = doc.nodes[ci].parent;
            }
        }
        cur = doc.nodes[i].parent;
    }
    None
}

fn ancestor_class_name(doc: &Doc, node: usize) -> Option<String> {
    let mut cur = Some(node);
    while let Some(i) = cur {
        let n = &doc.nodes[i];
        if n.tag == "class" {
            return xml::attr(doc, i, "name").map(String::from);
        }
        cur = n.parent;
    }
    None
}

fn find_node_by_key(doc: &Doc, key: &str) -> Option<usize> {
    let lay = layout::layout(doc, &HashSet::new(), false, false);
    lay.rows.iter().find(|r| r.key == key).map(|r| r.node)
}

fn find_key_for_element(
    doc: &Doc,
    tag: &str,
    name: &str,
    class_name: Option<&str>,
) -> Option<String> {
    let lay = layout::layout(doc, &HashSet::new(), false, false);
    lay.rows
        .iter()
        .find(|r| {
            let n = &doc.nodes[r.node];
            n.tag == tag
                && xml::attr(doc, r.node, "name") == Some(name)
                && class_name
                    .map(|c| ancestor_class_name(doc, r.node).as_deref() == Some(c))
                    .unwrap_or(true)
        })
        .map(|r| r.key.clone())
}

fn node_block_text(doc: &Doc, node: usize) -> String {
    doc.nodes[node]
        .lines
        .as_ref()
        .map(|l| l.join("\n"))
        .unwrap_or_default()
}

fn class_node_by_name(doc: &Doc, cls: &str) -> Option<usize> {
    (0..doc.nodes.len())
        .find(|&i| doc.nodes[i].tag == "class" && xml::attr(doc, i, "name") == Some(cls))
}

fn class_state_names(doc: &Doc, cls: &str) -> Vec<String> {
    let Some(cn) = class_node_by_name(doc, cls) else {
        return Vec::new();
    };
    xml::kids(doc, cn, "statechart")
        .into_iter()
        .flat_map(|m| xml::kids(doc, m, "state"))
        .filter_map(|s| xml::attr(doc, s, "name").map(String::from))
        .collect()
}

fn state_descendants(doc: &Doc, cls: &str, root_name: &str) -> Vec<String> {
    let Some(cn) = class_node_by_name(doc, cls) else {
        return Vec::new();
    };
    let mut sups: Vec<(String, Option<String>)> = Vec::new();
    for sc in xml::kids(doc, cn, "statechart") {
        for s in xml::kids(doc, sc, "state") {
            if let Some(n) = xml::attr(doc, s, "name") {
                sups.push((n.to_string(), xml::attr(doc, s, "super").map(String::from)));
            }
        }
    }
    let mut out = Vec::new();
    for (name, _) in &sups {
        let mut cur = sups
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, p)| p.clone());
        let mut depth = 0usize;
        while let Some(p) = cur {
            if p == root_name {
                out.push(name.clone());
                break;
            }
            depth += 1;
            if depth > sups.len() + 2 {
                break;
            }
            cur = sups
                .iter()
                .find(|(n, _)| *n == p)
                .and_then(|(_, pp)| pp.clone());
        }
    }
    out
}

fn state_target_options(doc: &Doc, cls: &str) -> Vec<String> {
    let Some(cn) = class_node_by_name(doc, cls) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sc in xml::kids(doc, cn, "statechart") {
        for s in xml::kids(doc, sc, "state") {
            let Some(name) = xml::attr(doc, s, "name") else {
                continue;
            };
            if !xml::kids(doc, s, "history").is_empty() {
                out.push(format!("{} (via history)", name));
            }
            out.push(name.to_string());
        }
    }
    out
}

fn owner_state_node(doc: &Doc, node: usize) -> Option<usize> {
    let mut cur = Some(node);
    while let Some(i) = cur {
        if doc.nodes[i].tag == "state" {
            return Some(i);
        }
        cur = doc.nodes[i].parent;
    }
    None
}

fn hsm_selection_info(doc: &Doc, key: &str) -> Option<SelectionInfo> {
    let node = find_node_by_key(doc, key)?;
    let n = &doc.nodes[node];
    let tag = n.tag.clone();
    let line = n.line;
    let name = xml::attr(doc, node, "name").unwrap_or("").to_string();
    let cls = ancestor_class_name(doc, node).unwrap_or_default();
    let owner_state = owner_state_node(doc, node);
    let owner_state_name = owner_state
        .and_then(|s| xml::attr(doc, s, "name").map(String::from))
        .unwrap_or_default();
    let all_states = class_state_names(doc, &cls);
    let state_targets = state_target_options(doc, &cls);

    let mut info = SelectionInfo {
        id: key.to_string(),
        tag: tag.clone(),
        name: name.clone(),
        cls: cls.clone(),
        state_name: owner_state_name.clone(),
        line,
        trig: xml::attr(doc, node, "trig").unwrap_or("").to_string(),
        target: xml::attr(doc, node, "target").unwrap_or("").to_string(),
        via: xml::attr(doc, node, "via").unwrap_or("").to_string(),
        type_name: xml::attr(doc, node, "type").unwrap_or("").to_string(),
        evt_type: xml::attr(doc, node, "evt").unwrap_or("").to_string(),
        state_target_options: state_targets,
        ..Default::default()
    };

    match tag.as_str() {
        "state" => {
            info.editable_name = true;
            info.state_name = name.clone();
            info.super_name = xml::attr(doc, node, "super").unwrap_or("").to_string();
            let descendants = state_descendants(doc, &cls, &name);
            let mut supers = vec!["(top-level)".to_string()];
            for s in &all_states {
                if s != &name && !descendants.contains(s) {
                    supers.push(s.clone());
                }
            }
            info.super_options = supers;
            info.prologue = xml::block_text(doc, node, "prologue").unwrap_or_default();
            info.entry = xml::block_text(doc, node, "entry").unwrap_or_default();
            info.exit = xml::block_text(doc, node, "exit").unwrap_or_default();
            if let Some(h) = xml::kids(doc, node, "history").into_iter().next() {
                info.history_type = xml::attr(doc, h, "type").unwrap_or("shallow").to_string();
            }
            if let Some(i) = xml::kids(doc, node, "initial").into_iter().next() {
                info.has_initial = true;
                info.initial_target = xml::attr(doc, i, "target").unwrap_or("").to_string();
            }
            info.initial_targets = descendants;
            info.title = format!("state {}", name);
        }
        "tran" => {
            info.title = format!("tran {}", info.trig);
            info.action = xml::block_text(doc, node, "action").unwrap_or_default();
            info.has_choices = doc.nodes[node]
                .children
                .iter()
                .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
            info.child_has_choice = doc.nodes[node]
                .children
                .iter()
                .any(|&c| doc.nodes[c].tag == "choice");
            info.child_has_else = doc.nodes[node]
                .children
                .iter()
                .any(|&c| doc.nodes[c].tag == "else");
            if let Some(st) = owner_state {
                let ts = xml::kids(doc, st, "tran");
                info.tran_index = ts.iter().position(|&t| t == node).unwrap_or(0);
                let trig = xml::attr(doc, node, "trig");
                info.nth = ts
                    .iter()
                    .copied()
                    .filter(|&t| xml::attr(doc, t, "trig") == trig)
                    .position(|t| t == node)
                    .unwrap_or(0);
            }
        }
        "choice" | "else" => {
            info.guard = xml::block_text(doc, node, "guard").unwrap_or_default();
            info.action = xml::block_text(doc, node, "action").unwrap_or_default();
            info.has_choices = doc.nodes[node]
                .children
                .iter()
                .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
            info.child_has_choice = doc.nodes[node]
                .children
                .iter()
                .any(|&c| doc.nodes[c].tag == "choice");
            info.child_has_else = doc.nodes[node]
                .children
                .iter()
                .any(|&c| doc.nodes[c].tag == "else");
            let role = if let Some(p) = doc.nodes[node].parent {
                let branches: Vec<usize> = doc.nodes[p]
                    .children
                    .iter()
                    .copied()
                    .filter(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"))
                    .collect();
                let idx = branches.iter().position(|&b| b == node).unwrap_or(0);
                if tag == "else" {
                    "else".to_string()
                } else if idx == 0 {
                    "if".to_string()
                } else {
                    "else if".to_string()
                }
            } else {
                tag.clone()
            };
            info.branch_role = role.clone();
            info.title = format!("{} segment", role);
        }
        "initial" | "history" => {
            if owner_state_name.is_empty() {
                info.initial_targets = all_states.clone();
            } else {
                info.initial_targets = state_descendants(doc, &cls, &owner_state_name);
            }
            info.action = xml::block_text(doc, node, "action").unwrap_or_default();
            if tag == "history" {
                info.history_type = xml::attr(doc, node, "type")
                    .unwrap_or("shallow")
                    .to_string();
                info.title = format!(
                    "history {}",
                    if info.history_type == "deep" {
                        "H*"
                    } else {
                        "H"
                    }
                );
            } else {
                info.title = format!("initial -> {}", info.target);
            }
        }
        "entry" | "exit" => {
            let content = node_block_text(doc, node);
            if tag == "entry" {
                info.entry = content;
            } else {
                info.exit = content;
            }
            info.title = format!("{} of {}", tag, info.state_name);
        }
        "attribute" | "operation" => {
            info.editable_name = true;
            info.op_code = if tag == "operation" {
                xml::block_text(doc, node, "code").unwrap_or_default()
            } else {
                String::new()
            };
            info.title = format!("{} {}", tag, name);
        }
        "class" => {
            info.editable_name = true;
            info.has_statechart = !xml::kids(doc, node, "statechart").is_empty();
            info.title = format!("class {}", name);
        }
        "package" => {
            info.editable_name = true;
            info.title = format!("package {}", name);
        }
        "statechart" => {
            info.title = "SM (statechart)".to_string();
            info.initial_targets = all_states.clone();
            if let Some(i) = xml::kids(doc, node, "initial").into_iter().next() {
                info.has_initial = true;
                info.initial_target = xml::attr(doc, i, "target").unwrap_or("").to_string();
            }
        }
        "model" => {
            info.title = "model".to_string();
        }
        "file" => {
            let path = xml::attr(doc, node, "path").unwrap_or("").to_string();
            info.name = path.clone();
            info.title = format!("file {}", path);
        }
        other => {
            info.title = if name.is_empty() {
                other.to_string()
            } else {
                format!("{} {}", other, name)
            };
        }
    }
    Some(info)
}

fn model_outline(doc: &Doc) -> Vec<TreeNode> {
    let lay = layout::layout(doc, &HashSet::new(), false, false);
    let mut keys: HashMap<usize, String> = HashMap::new();
    for row in &lay.rows {
        keys.entry(row.node).or_insert_with(|| row.key.clone());
    }
    fn type_or(doc: &Doc, node: usize, fallback: &str) -> String {
        xml::attr(doc, node, "type")
            .filter(|t| !t.is_empty())
            .map(String::from)
            .unwrap_or_else(|| fallback.to_string())
    }
    fn member_node(doc: &Doc, key: String, child: usize) -> TreeNode {
        let name = xml::attr(doc, child, "name").unwrap_or("?").to_string();
        match doc.nodes[child].tag.as_str() {
            "attribute" => TreeNode::typed(
                key,
                NodeKind::Attribute,
                name,
                type_or(doc, child, "attribute"),
                vec![],
            ),
            _ => TreeNode::typed(
                key,
                NodeKind::Operation,
                name,
                type_or(doc, child, "operation"),
                vec![],
            ),
        }
    }
    fn walk_package(doc: &Doc, keys: &HashMap<usize, String>, node: usize) -> Vec<TreeNode> {
        let key_of = |n: usize| {
            keys.get(&n)
                .cloned()
                .unwrap_or_else(|| layout::node_key(doc, n))
        };
        let mut out = Vec::new();
        for &c in &doc.nodes[node].children {
            match doc.nodes[c].tag.as_str() {
                "package" => {
                    let name = xml::attr(doc, c, "name").unwrap_or("?").to_string();
                    let children = walk_package(doc, keys, c);
                    out.push(TreeNode::typed(
                        key_of(c),
                        NodeKind::Package,
                        name,
                        "package",
                        children,
                    ));
                }
                "attribute" | "operation" => {
                    out.push(member_node(doc, key_of(c), c));
                }
                "class" => {
                    let mut children = Vec::new();
                    for &child in &doc.nodes[c].children {
                        match doc.nodes[child].tag.as_str() {
                            "attribute" | "operation" => {
                                children.push(member_node(doc, key_of(child), child));
                            }
                            "statechart" => {
                                if xml::kids(doc, c, "statechart").first() != Some(&child) {
                                    continue;
                                }
                                let meta = xml::attr(doc, child, "evt")
                                    .filter(|e| !e.is_empty())
                                    .unwrap_or("statechart")
                                    .to_string();
                                children.push(TreeNode::typed(
                                    key_of(child),
                                    NodeKind::Statechart,
                                    "SM",
                                    meta,
                                    vec![],
                                ));
                            }
                            _ => {}
                        }
                    }
                    let name = xml::attr(doc, c, "name").unwrap_or("?").to_string();
                    out.push(TreeNode::typed(
                        key_of(c),
                        NodeKind::Class,
                        name,
                        "class",
                        children,
                    ));
                }
                _ => {}
            }
        }
        out
    }

    walk_package(doc, &keys, doc.root)
}

fn insert_dir_path(nodes: &mut Vec<TreeNode>, segs: &[&str], acc: &str) {
    let Some((first, rest)) = segs.split_first() else {
        return;
    };
    let dir_id = format!("dir:{}{}/", acc, first);
    let child_acc = format!("{}{}/", acc, first);
    if let Some(idx) = nodes.iter().position(|node| node.id == dir_id) {
        if !rest.is_empty() {
            insert_dir_path(&mut nodes[idx].children, rest, &child_acc);
        }
        return;
    }
    let mut children = Vec::new();
    if !rest.is_empty() {
        insert_dir_path(&mut children, rest, &child_acc);
    }
    nodes.push(TreeNode::branch(dir_id, *first, children));
}

fn insert_file_path(nodes: &mut Vec<TreeNode>, segs: &[&str], acc: &str) {
    let Some((first, rest)) = segs.split_first() else {
        return;
    };
    if rest.is_empty() {
        let full = if acc.is_empty() {
            first.to_string()
        } else {
            format!("{}{}", acc, first)
        };
        nodes.push(TreeNode::leaf(format!("file:{}", full), *first));
        return;
    }
    let dir_id = format!("dir:{}{}/", acc, first);
    let child_acc = format!("{}{}/", acc, first);
    if let Some(idx) = nodes.iter().position(|node| node.id == dir_id) {
        insert_file_path(&mut nodes[idx].children, rest, &child_acc);
        return;
    }
    let mut children = Vec::new();
    insert_file_path(&mut children, rest, &child_acc);
    nodes.push(TreeNode::branch(dir_id, *first, children));
}

fn build_file_tree(paths: &[String]) -> Vec<TreeNode> {
    let mut nodes: Vec<TreeNode> = Vec::new();
    for path in paths {
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            continue;
        }
        if path.ends_with('/') {
            insert_dir_path(&mut nodes, &segs, "");
        } else {
            insert_file_path(&mut nodes, &segs, "");
        }
    }
    nodes
}

fn codegen_language(label: &str) -> Option<codegen::Language> {
    match label {
        "C" => Some(codegen::Language::C),
        "Rust" => Some(codegen::Language::Rust),
        _ => None,
    }
}

/// Remembered codegen language lives in the model root: codegen="C"|"Rust".
fn language_from_doc(doc: &Doc) -> String {
    xml::attr(doc, doc.root, "codegen")
        .filter(|v| codegen_language(v).is_some())
        .unwrap_or(DEFAULT_LANGUAGE)
        .to_string()
}

fn generate_model_files(text: &str, lang: codegen::Language, base: &Path) -> Result<usize, String> {
    let files = codegen::generate_files(text, lang)?;
    for f in &files {
        let p = Path::new(&f.path);
        if p.is_absolute() || f.path.starts_with('/') || f.path.contains('\\') {
            return Err(format!("invalid output path: {}", f.path));
        }
    }
    let mut count = 0usize;
    for f in &files {
        let p = base.join(&f.path);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir failed for {}: {}", f.path, e))?;
        }
        if p.exists() {
            clear_readonly(&p).map_err(|e| format!("write failed: {}: {}", f.path, e))?;
        }
        std::fs::write(&p, &f.content).map_err(|e| format!("write failed: {}: {}", f.path, e))?;
        set_readonly(&p).map_err(|e| format!("write failed: {}: {}", f.path, e))?;
        count += 1;
    }
    Ok(count)
}

#[cfg(windows)]
fn wsl_unc_parts(path: &Path) -> Option<(String, String)> {
    let s = path.to_string_lossy().replace('/', "\\");
    let lower = s.to_lowercase();
    let rest = if let Some(i) = lower.find("wsl.localhost\\") {
        &s[i + "wsl.localhost\\".len()..]
    } else if let Some(i) = lower.find("wsl$\\") {
        &s[i + "wsl$\\".len()..]
    } else {
        return None;
    };
    let mut it = rest.splitn(2, '\\');
    let distro = it.next().unwrap_or("");
    let tail = it.next().unwrap_or("");
    if distro.is_empty() {
        return None;
    }
    let linux = format!("/{}", tail.replace('\\', "/"));
    Some((distro.to_string(), linux))
}

#[cfg(windows)]
fn wsl_cmd(distro: &str, args: &[&str]) -> std::io::Result<std::process::ExitStatus> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("wsl.exe");
    cmd.arg("-d").arg(distro).arg("--");
    for a in args {
        cmd.arg(a);
    }
    cmd.creation_flags(0x0800_0000);
    cmd.status()
}

#[cfg(windows)]
fn wsl_chmod(path: &Path, spec: &str) -> Option<Result<(), String>> {
    let (distro, linux) = wsl_unc_parts(path)?;
    match wsl_cmd(&distro, &["chmod", spec, &linux]) {
        Ok(st) if st.success() => Some(Ok(())),
        Ok(st) => Some(Err(format!("wsl chmod {} failed ({})", spec, st))),
        Err(e) => Some(Err(format!("wsl chmod failed: {}", e))),
    }
}

fn clear_readonly(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if let Some(res) = wsl_chmod(path, "u+w") {
            return res;
        }
    }
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return Ok(()),
    };
    let mut perms = meta.permissions();
    if perms.readonly() {
        perms.set_readonly(false);
        std::fs::set_permissions(path, perms)
            .map_err(|e| format!("clear readonly failed: {}", e))?;
    }
    Ok(())
}

fn set_readonly(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if let Some(res) = wsl_chmod(path, "a-w") {
            return res;
        }
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("metadata failed: {}", e))?;
    let mut perms = meta.permissions();
    if !perms.readonly() {
        perms.set_readonly(true);
        std::fs::set_permissions(path, perms).map_err(|e| format!("set readonly failed: {}", e))?;
    }
    Ok(())
}

fn umodel_outline(doc: &um_xml::Doc) -> Vec<TreeNode> {
    fn kind_of(tag: &str) -> Option<NodeKind> {
        match tag {
            "package" => Some(NodeKind::Package),
            "subsystem" => Some(NodeKind::Subsystem),
            "component" => Some(NodeKind::Component),
            "interface" => Some(NodeKind::Interface),
            _ => None,
        }
    }
    fn walk(doc: &um_xml::Doc, node: usize) -> Vec<TreeNode> {
        let mut out = Vec::new();
        for &c in &doc.nodes[node].children {
            let tag = doc.nodes[c].tag.as_str();
            if umodel_core::is_member(tag) {
                let key = umodel_core::node_key(doc, c);
                let name = um_xml::attr(doc, c, "name").unwrap_or("?").to_string();
                let ty = um_xml::attr(doc, c, "type").unwrap_or("").to_string();
                let meta = if ty.is_empty() { tag.to_string() } else { ty };
                let kind = if tag == "attribute" {
                    NodeKind::Attribute
                } else {
                    NodeKind::Operation
                };
                out.push(TreeNode::typed(key, kind, name, meta, vec![]));
                continue;
            }
            let Some(kind) = kind_of(tag) else {
                continue;
            };
            let key = umodel_core::node_key(doc, c);
            let name = um_xml::attr(doc, c, "name").unwrap_or("?").to_string();
            let meta = if tag == "interface" {
                let role = um_xml::attr(doc, c, "role").unwrap_or("provides");
                format!("interface · {}", role)
            } else {
                kind_label(tag).to_string()
            };
            let kids = walk(doc, c);
            out.push(TreeNode::typed(key, kind, name, meta, kids));
        }
        out
    }
    walk(doc, doc.root)
}

fn kind_label(tag: &str) -> &'static str {
    match tag {
        "package" => "package",
        "subsystem" => "subsystem",
        "component" => "component",
        "interface" => "interface",
        "note" => "note",
        _ => "",
    }
}

fn umodel_selection_info(doc: &um_xml::Doc, key: &str) -> Option<SelectionInfo> {
    let info = um_layout::info_for_key(doc, key)?;
    let mut s = SelectionInfo::default();
    s.id = key.to_string();
    s.line = info.line;
    if umodel_core::is_member(&info.kind) {
        s.tag = if info.kind == "attribute" {
            "umodel_attr"
        } else {
            "umodel_op"
        }
        .to_string();
        s.title = format!("{} {}", info.kind, info.name);
        s.name = info.name;
        s.type_name = info.type_name;
        s.op_code = info.code;
        s.action = info.note;
    } else if umodel_core::is_relation(&info.kind) {
        s.tag = "umodel_rel".to_string();
        s.title = format!(
            "{} {} → {}",
            info.kind,
            info.from.rsplit("::").next().unwrap_or(&info.from),
            info.to.rsplit("::").next().unwrap_or(&info.to)
        );
        s.type_name = info.kind;
        s.super_name = info.from;
        s.target = info.to;
        s.trig = info.label;
        s.action = info.note;
    } else {
        s.tag = "umodel".to_string();
        s.title = format!("{} {}", info.kind, info.name);
        s.name = info.name;
        if info.kind == "interface" {
            s.umodel_role = if info.role.is_empty() {
                "provides".to_string()
            } else {
                info.role
            };
        }
        s.type_name = info.kind;
        s.action = info.note;
    }
    Some(s)
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let shell = ShellFlow::new();
        let toolbar = cx.new(|cx| Toolbar::new(window, cx));
        let explorer = cx.new(|_| ExplorerPane::new());
        let window_space = cx.new(|cx| WindowSpace::new(window, cx));
        let inspector = cx.new(|cx| InspectorPane::new(window, cx));
        let status_bar = cx.new(|_| StatusBar::new());

        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &toolbar,
            window,
            |this, _, event: &ToolbarEvent, window, cx| {
                this.on_toolbar(event.clone(), window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &explorer,
            window,
            |this, _, event: &ExplorerEvent, window, cx| match event {
                ExplorerEvent::Select { id, label } => {
                    let id = id.clone();
                    let label = label.clone();
                    if let Some(path) = id.strip_prefix("file:") {
                        let path = path.to_string();
                        let content = this
                            .doc
                            .as_ref()
                            .and_then(|doc| doc.template_for(&path))
                            .unwrap_or_default();
                        this.window_space.update(cx, |space, cx| {
                            space.ensure_file_window(&path, &content, window, cx)
                        });
                        this.status = format!("outline: {}", label);
                        this.error = None;
                    } else if let Some(u) = this.umodel.as_ref() {
                        let title = format!("UML — {}", u.name);
                        let key = id.clone();
                        this.window_space
                            .update(cx, |space, cx| space.ensure_uml_window(&title, cx));
                        this.select(key, window, cx);
                    } else {
                        let sm = this.doc.as_ref().and_then(|doc| {
                            find_node_by_key(&doc.doc, &id)
                                .and_then(|node| sm_info_for_node(&doc.doc, node))
                        });
                        if let Some((sm_id, title)) = sm {
                            this.window_space
                                .update(cx, |space, cx| space.ensure_sm_window(&sm_id, &title, cx));
                        }
                    }
                    this.select(id, window, cx);
                }
                ExplorerEvent::AddPackage { parent_key } => {
                    let parent_key = parent_key.clone();
                    this.open_new_package_dialog(parent_key, window, cx);
                }
                ExplorerEvent::AddClass { package_key } => {
                    let package_key = package_key.clone();
                    this.open_new_class_dialog(package_key, window, cx);
                }
                ExplorerEvent::AddAttribute { class_key } => {
                    let class_key = class_key.clone();
                    this.open_new_attribute_dialog(class_key, window, cx);
                }
                ExplorerEvent::AddOperation { class_key } => {
                    let class_key = class_key.clone();
                    this.open_new_operation_dialog(class_key, window, cx);
                }
                ExplorerEvent::AddStatechart { class_key } => {
                    let class_key = class_key.clone();
                    this.add_statechart_entry(&class_key, window, cx);
                }
                ExplorerEvent::AddFile { parent } => {
                    let parent = parent.clone();
                    this.open_generated_entry_dialog(parent, false, window, cx);
                }
                ExplorerEvent::AddFolder { parent } => {
                    let parent = parent.clone();
                    this.open_generated_entry_dialog(parent, true, window, cx);
                }
                ExplorerEvent::Delete { target } => {
                    let target = target.clone();
                    this.delete_generated_entry(&target, window, cx);
                }
                ExplorerEvent::DeleteModel { key } => {
                    let key = key.clone();
                    this.delete_model_entry(&key, window, cx);
                }
                ExplorerEvent::UmlAddElement { parent_key, kind } => {
                    let parent = parent_key.clone();
                    let kind = kind.clone();
                    this.apply_uml_action(&parent, UmlAction::AddElement(kind), window, cx);
                }
                ExplorerEvent::UmlAddMember {
                    interface_key,
                    kind,
                } => {
                    let iface = interface_key.clone();
                    let kind = kind.clone();
                    this.apply_uml_action(&iface, UmlAction::AddMember(kind), window, cx);
                }
                ExplorerEvent::UmlDelete { key } => {
                    let key = key.clone();
                    this.apply_uml_action(&key, UmlAction::Delete, window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &window_space,
            window,
            |this, _, event: &WindowSpaceEvent, window, cx| match event {
                WindowSpaceEvent::Select(id) => this.select(id.clone(), window, cx),
                WindowSpaceEvent::ToggleFold(key) => {
                    if let Some(u) = this.umodel.as_mut() {
                        if !u.folded.remove(key) {
                            u.folded.insert(key.clone());
                        }
                    } else if let Some(doc) = this.doc.as_mut() {
                        if !doc.folded.remove(key) {
                            doc.folded.insert(key.clone());
                        }
                    }
                    this.refresh_ui(window, cx);
                    cx.notify();
                }
                WindowSpaceEvent::Delete(key) => {
                    let key = key.clone();
                    this.delete_hsm_by_key(&key, window, cx);
                }
                WindowSpaceEvent::AddTopState(key) => {
                    let key = key.clone();
                    this.open_add_top_state_dialog(key, window, cx);
                }
                WindowSpaceEvent::SetTopInitial { key, target } => {
                    let key = key.clone();
                    let target = target.clone();
                    this.apply_top_initial(&key, &target, window, cx);
                }
                WindowSpaceEvent::UmlAction { key, action } => {
                    let key = key.clone();
                    let action = action.clone();
                    this.apply_uml_action(&key, action, window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inspector,
            window,
            |this, _, event: &InspectorEvent, window, cx| {
                let InspectorEvent::Op(op) = event;
                this.apply_inspector_op(op.clone(), window, cx);
            },
        ));

        let mut ws = Self {
            shell,
            doc: None,
            umodel: None,
            selection: None,
            status: "ready".to_string(),
            error: None,
            toolbar,
            explorer,
            window_space,
            inspector,
            status_bar,
            focus_handle,
            _subs: subs,
        };
        ws.refresh_ui(window, cx);
        ws
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let key = ks.key.as_str();
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;

        // Dialogs own Enter/Escape while open.
        if window.has_active_dialog(cx) {
            return;
        }

        if ctrl {
            let action = if !shift && key.eq_ignore_ascii_case("n") {
                Some(ToolbarEvent::NewModel)
            } else if !shift && key.eq_ignore_ascii_case("o") {
                Some(ToolbarEvent::OpenModel)
            } else if shift && key.eq_ignore_ascii_case("s") {
                Some(ToolbarEvent::SaveAs)
            } else if !shift && key.eq_ignore_ascii_case("s") {
                Some(ToolbarEvent::Save)
            } else if !shift && key.eq_ignore_ascii_case("w") {
                Some(ToolbarEvent::CloseDocument)
            } else if shift && key.eq_ignore_ascii_case("z")
                || !shift && key.eq_ignore_ascii_case("y")
            {
                Some(ToolbarEvent::Redo)
            } else if !shift && key.eq_ignore_ascii_case("z") {
                Some(ToolbarEvent::Undo)
            } else if !shift && key.eq_ignore_ascii_case("g") {
                Some(ToolbarEvent::Generate)
            } else {
                None
            };
            if let Some(action) = action {
                self.on_toolbar(action, window, cx);
                cx.notify();
                return;
            }
        }

        if !self.focus_handle.is_focused(window) {
            return;
        }

        if key == "escape" {
            if self.selection.take().is_some() {
                self.inspector
                    .update(cx, |pane, cx| pane.set_target(None, window, cx));
                self.status = "selection cleared".to_string();
                self.error = None;
                self.refresh_ui(window, cx);
                cx.notify();
            }
            return;
        }

        if key == "delete" || key == "backspace" {
            if let Some(sel) = self.selection.clone() {
                if sel.starts_with("file:") || sel.starts_with("dir:") {
                    self.delete_generated_entry(&sel, window, cx);
                    cx.notify();
                }
            }
            return;
        }

        if key == "enter" {
            if let Some(sel) = self.selection.clone() {
                if let Some(path) = sel.strip_prefix("file:") {
                    let path = path.to_string();
                    let content = self
                        .doc
                        .as_ref()
                        .and_then(|doc| doc.template_for(&path))
                        .unwrap_or_default();
                    self.window_space.update(cx, |space, cx| {
                        space.ensure_file_window(&path, &content, window, cx)
                    });
                    cx.notify();
                } else {
                    let sm = self.doc.as_ref().and_then(|doc| {
                        find_node_by_key(&doc.doc, &sel)
                            .and_then(|node| sm_info_for_node(&doc.doc, node))
                    });
                    if let Some((sm_id, title)) = sm {
                        self.window_space
                            .update(cx, |space, cx| space.ensure_sm_window(&sm_id, &title, cx));
                        cx.notify();
                    }
                }
            }
        }
    }

    fn refresh_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = match (&self.doc, &self.umodel) {
            (Some(doc), _) => format!("{} — sm_hub", doc.name),
            (_, Some(u)) => format!("{} — sm_hub", u.name),
            _ => "sm_hub".to_string(),
        };
        window.set_window_title(&title);
        let props = ToolbarProps {
            has_document: self.doc.is_some() || self.umodel.is_some(),
            dirty: self.shell.dirty(),
            can_undo: self
                .doc
                .as_ref()
                .map(|doc| !doc.undo_stack.is_empty())
                .unwrap_or(false),
            can_redo: self
                .doc
                .as_ref()
                .map(|doc| !doc.redo_stack.is_empty())
                .unwrap_or(false),
            is_umodel: self.umodel.is_some(),
        };
        let language = self
            .doc
            .as_ref()
            .map(|doc| doc.language.clone())
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_string());
        self.toolbar.update(cx, |toolbar, cx| {
            toolbar.set_props(props);
            toolbar.set_language(&language, window, cx);
        });

        let selected = self.selection.clone();
        let (hsm_doc, folded) = match &self.doc {
            Some(doc) => (Some(doc.doc.clone()), doc.folded.clone()),
            None => (None, HashSet::new()),
        };
        let uml_doc = self.umodel.as_ref().map(|u| u.doc.clone());
        let uml_folded = self
            .umodel
            .as_ref()
            .map(|u| u.folded.clone())
            .unwrap_or_default();
        let sm_list = hsm_doc.as_ref().map(sm_infos).unwrap_or_default();
        let scopes: HashMap<String, (usize, usize)> = sm_list
            .iter()
            .map(|info| (info.id.clone(), (info.class_node, info.statechart_node)))
            .collect();
        self.window_space.update(cx, |space, cx| {
            let stale: Vec<String> = space
                .sm_views()
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| !scopes.contains_key(id))
                .collect();
            for id in stale {
                space.remove_sm_view(&id, cx);
            }
            for (id, pane) in space.sm_views() {
                let scope = scopes.get(&id).copied();
                pane.update(cx, |pane, cx| {
                    pane.set_view(
                        hsm_doc.clone(),
                        scope.map(|s| s.0),
                        scope.map(|s| s.1),
                        folded.clone(),
                        selected.clone(),
                    );
                    cx.notify();
                });
            }
            if let Some(pane) = space.uml_view() {
                pane.update(cx, |pane, cx| {
                    pane.set_view(uml_doc.clone(), uml_folded.clone(), selected.clone());
                    cx.notify();
                });
            }
            cx.notify();
        });

        let content = self.explorer_content();
        self.explorer.update(cx, |explorer, cx| {
            explorer.set_content(content, selected);
            cx.notify();
        });

        let status = self.status.clone();
        let error = self.error.clone();
        self.status_bar.update(cx, |bar, cx| {
            bar.set(status, error);
            cx.notify();
        });
    }

    fn explorer_content(&self) -> ExplorerContent {
        if let Some(u) = &self.umodel {
            return ExplorerContent {
                has_document: true,
                is_umodel: true,
                model: umodel_outline(&u.doc),
                files: Vec::new(),
            };
        }
        let Some(doc) = &self.doc else {
            return ExplorerContent::default();
        };
        let model = model_outline(&doc.doc);
        let files = build_file_tree(&doc.file_paths());
        ExplorerContent {
            has_document: true,
            is_umodel: false,
            model,
            files,
        }
    }

    fn dispatch_shell(&mut self, event: ShellEvt, window: &mut Window, cx: &mut Context<Self>) {
        let effects = self.shell.dispatch(&event);
        if !self.shell.has_document() && (self.doc.is_some() || self.umodel.is_some()) {
            self.doc = None;
            self.umodel = None;
            self.selection = None;
            self.status = "document closed".to_string();
            self.error = None;
            self.window_space
                .update(cx, |space, cx| space.clear_windows(cx));
            self.inspector
                .update(cx, |pane, cx| pane.set_target(None, window, cx));
        }
        self.refresh_ui(window, cx);
        self.run_effects(effects, window, cx);
    }

    fn run_effects(
        &mut self,
        effects: Vec<ShellEffect>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            match effect {
                ShellEffect::ShowNewDialog => self.open_new_dialog(window, cx),
                ShellEffect::ShowOpenDialog => self.open_open_dialog(window, cx),
                ShellEffect::ShowSaveAsDialog => self.open_save_as_dialog(window, cx),
                ShellEffect::ShowDiscardConfirm => self.open_discard_confirm(window, cx),
                ShellEffect::SaveDocument => {
                    let write = if let Some(u) = &self.umodel {
                        std::fs::write(&u.path, &u.text).map(|_| u.name.clone())
                    } else {
                        match &self.doc {
                            Some(doc) => {
                                std::fs::write(&doc.path, &doc.text).map(|_| doc.name.clone())
                            }
                            None => Ok(String::new()),
                        }
                    };
                    match write {
                        Ok(name) => {
                            self.status = format!("saved {}", name);
                            self.error = self.doc.as_ref().and_then(|d| d.first_error());
                            self.dispatch_shell(ShellEvt::SAVED_SIG, window, cx);
                        }
                        Err(e) => {
                            self.status = "save failed".to_string();
                            self.error = Some(format!("save failed: {}", e));
                            self.refresh_ui(window, cx);
                        }
                    }
                }
                ShellEffect::Generate => self.generate_current_document(window, cx),
            }
        }
    }

    fn on_toolbar(&mut self, event: ToolbarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ToolbarEvent::NewModel => {
                if self.shell.has_document() {
                    self.open_new_dialog(window, cx);
                } else {
                    self.dispatch_shell(ShellEvt::NEW_MODEL_SIG, window, cx);
                }
            }
            ToolbarEvent::OpenModel => self.dispatch_shell(ShellEvt::OPEN_MODEL_SIG, window, cx),
            ToolbarEvent::Save => {
                // Ctrl+S / Save commits all pending Inspector field edits first, without
                // reloading fields between ops (keeps remaining drafts and caret/scroll).
                let pending = self.inspector.update(cx, |pane, cx| pane.pending_ops(cx));
                if !pending.is_empty() {
                    for op in pending {
                        self.apply_inspector_op_ex(op, false, window, cx);
                        if self.inspector.read(cx).mode() == "error" {
                            return;
                        }
                    }
                    let info = self.current_selection_info();
                    self.inspector
                        .update(cx, |pane, cx| pane.set_target(info, window, cx));
                }
                if self.shell.has_document() {
                    self.dispatch_shell(ShellEvt::SAVE_SIG, window, cx);
                }
            }
            ToolbarEvent::SaveAs => {
                if self.umodel.is_some() {
                    return;
                }
                if self.shell.has_document() {
                    self.dispatch_shell(ShellEvt::SAVE_AS_SIG, window, cx);
                }
            }
            ToolbarEvent::CloseDocument => {
                self.dispatch_shell(ShellEvt::CLOSE_DOCUMENT_SIG, window, cx)
            }
            ToolbarEvent::Undo => self.undo(window, cx),
            ToolbarEvent::Redo => self.redo(window, cx),
            ToolbarEvent::Generate => {
                if self.umodel.is_some() {
                    return;
                }
                if self.shell.has_document() {
                    let pending = self.inspector.update(cx, |pane, cx| pane.pending_ops(cx));
                    if !pending.is_empty() {
                        for op in pending {
                            self.apply_inspector_op_ex(op, false, window, cx);
                            if self.inspector.read(cx).mode() == "error" {
                                return;
                            }
                        }
                        let info = self.current_selection_info();
                        self.inspector
                            .update(cx, |pane, cx| pane.set_target(info, window, cx));
                    }
                    self.dispatch_shell(ShellEvt::GENERATE_SIG, window, cx);
                }
            }
            ToolbarEvent::LanguageChanged(lang) => {
                if self.umodel.is_some() {
                    return;
                }
                if codegen_language(&lang).is_none() {
                    self.status = "language failed".to_string();
                    self.error = Some(format!("unsupported language: {}", lang));
                    self.refresh_ui(window, cx);
                    return;
                }
                let Some((text, name, already)) = self.doc.as_ref().map(|doc| {
                    let has_attr =
                        xml::attr(&doc.doc, doc.doc.root, "codegen") == Some(lang.as_str());
                    (
                        doc.text.clone(),
                        doc.name.clone(),
                        doc.language == lang && has_attr,
                    )
                }) else {
                    self.status = format!("language: {} (no model open)", lang);
                    self.error = None;
                    self.refresh_ui(window, cx);
                    return;
                };
                if already {
                    self.status = format!("language: {} (bound to {})", lang, name);
                    self.error = self.doc.as_ref().and_then(|d| d.first_error());
                    self.refresh_ui(window, cx);
                    return;
                }
                let edits = match ops::set_codegen_language(&text, &lang) {
                    Ok(e) => e,
                    Err(e) => {
                        self.status = "language failed".to_string();
                        self.error = Some(e.msg);
                        self.refresh_ui(window, cx);
                        return;
                    }
                };
                let applied = match ops::apply(&text, &edits) {
                    Ok(a) => a,
                    Err(e) => {
                        self.status = "language failed".to_string();
                        self.error = Some(e.msg);
                        self.refresh_ui(window, cx);
                        return;
                    }
                };
                if let Some(doc) = self.doc.as_mut() {
                    doc.language = lang.clone();
                    doc.text = applied.text;
                    doc.reparse();
                }
                let status = format!("language: {} (bound to {})", lang, name);
                self.commit_document_change(status, window, cx);
            }
        }
    }

    fn selection_info_for_key(&self, id: &str) -> Option<SelectionInfo> {
        if let Some(u) = &self.umodel {
            return umodel_selection_info(&u.doc, id);
        }
        let doc = self.doc.as_ref()?;
        hsm_selection_info(&doc.doc, id)
    }

    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        let info = self.selection_info_for_key(&id);
        self.selection = Some(id);
        self.inspector
            .update(cx, |pane, cx| pane.set_target(info, window, cx));
        self.refresh_ui(window, cx);
    }

    fn current_selection_info(&self) -> Option<SelectionInfo> {
        let id = self.selection.as_ref()?;
        self.selection_info_for_key(id)
    }

    fn inspector_fail(&mut self, msg: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.status = "operation failed".to_string();
        self.error = Some(msg.to_string());
        self.inspector
            .update(cx, |pane, cx| pane.apply_failed(msg, cx));
        self.refresh_ui(window, cx);
    }

    fn generate_current_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let language = doc.language.clone();
        let Some(lang) = codegen_language(&language) else {
            self.status = "generate failed".to_string();
            self.error = Some(format!("unsupported language: {}", language));
            self.refresh_ui(window, cx);
            return;
        };
        let text = doc.text.clone();
        let base = doc
            .path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        match generate_model_files(&text, lang, &base) {
            Ok(count) => {
                let name = doc.name.clone();
                self.status = format!(
                    "generated {} file(s) (read-only) for {} -> {}",
                    count, language, name
                );
                self.error = self.doc.as_ref().and_then(|d| d.first_error());
            }
            Err(e) => {
                self.status = "generate failed".to_string();
                self.error = Some(format!("generate failed: {}", e));
            }
        }
        self.refresh_ui(window, cx);
    }

    fn write_document_to_disk(&self) -> Result<(), String> {
        if let Some(u) = &self.umodel {
            return std::fs::write(&u.path, &u.text).map_err(|e| format!("save failed: {}", e));
        }
        let Some(doc) = self.doc.as_ref() else {
            return Ok(());
        };
        std::fs::write(&doc.path, &doc.text).map_err(|e| format!("save failed: {}", e))
    }

    /// Persist after every successful model edit; on failure stay dirty and report.
    fn commit_document_change(
        &mut self,
        status: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.write_document_to_disk() {
            Ok(()) => {
                self.status = format!("{} · saved", status);
                self.error = self.doc.as_ref().and_then(|d| d.first_error());
                self.dispatch_shell(ShellEvt::SAVED_SIG, window, cx);
            }
            Err(err) => {
                self.status = status;
                self.error = Some(err);
                self.dispatch_shell(ShellEvt::EDIT_SIG, window, cx);
            }
        }
    }

    fn finish_inspector_op(
        &mut self,
        res: Result<Vec<ops::Edit>, ops::OpError>,
        after: SelectionAfter,
        status: String,
        reload_fields: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edits = match res {
            Ok(edits) => edits,
            Err(err) => {
                self.inspector_fail(&err.msg, window, cx);
                return;
            }
        };
        let Some(old_text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return;
        };
        if edits.is_empty() {
            self.status = format!("{} (no change)", status);
            self.error = self.doc.as_ref().and_then(|d| d.first_error());
            if reload_fields {
                let info = self.current_selection_info();
                self.inspector
                    .update(cx, |pane, cx| pane.set_target(info, window, cx));
            }
            self.refresh_ui(window, cx);
            return;
        }
        let applied = match ops::apply(&old_text, &edits) {
            Ok(applied) => applied,
            Err(err) => {
                self.inspector_fail(&err.msg, window, cx);
                return;
            }
        };
        if let Some(doc) = self.doc.as_mut() {
            doc.undo_stack.push(old_text);
            doc.redo_stack.clear();
            doc.text = applied.text;
            doc.reparse();
        }
        let new_sel = match after {
            SelectionAfter::Clear => None,
            SelectionAfter::Keep => self.selection.clone(),
            SelectionAfter::Find { tag, name, cls } => self
                .doc
                .as_ref()
                .and_then(|doc| find_key_for_element(&doc.doc, &tag, &name, cls.as_deref())),
            SelectionAfter::Exact(id) => id,
        };
        self.selection = new_sel;
        if reload_fields {
            let info = self.current_selection_info();
            self.inspector
                .update(cx, |pane, cx| pane.set_target(info, window, cx));
        }
        self.commit_document_change(status, window, cx);
    }

    fn apply_uml_action(
        &mut self,
        key: &str,
        action: UmlAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.umodel.as_ref().map(|u| u.text.clone()) else {
            return;
        };
        match action {
            UmlAction::MoveUp | UmlAction::MoveDown => {
                if key.is_empty() {
                    return;
                }
                let dir = if matches!(action, UmlAction::MoveUp) {
                    -1
                } else {
                    1
                };
                let Some(kind) = self
                    .umodel
                    .as_ref()
                    .and_then(|u| um_layout::info_for_key(&u.doc, key))
                    .map(|i| i.kind)
                else {
                    return;
                };
                let res = if matches!(kind.as_str(), "dependency" | "realize") {
                    umodel_core::ops::move_dependency(&text, key, dir)
                } else {
                    umodel_core::ops::move_element(&text, key, dir)
                };
                let status = format!("moved {} {}", kind, if dir < 0 { "up" } else { "down" });
                self.finish_umodel_text(res, status, Some(key.to_string()), false, window, cx);
            }
            UmlAction::Delete => {
                if key.is_empty() {
                    return;
                }
                let res = umodel_core::ops::delete_node(&text, key);
                self.finish_umodel_text(
                    res,
                    "deleted UML node".to_string(),
                    None,
                    true,
                    window,
                    cx,
                );
            }
            UmlAction::AddElement(kind) => {
                let parent = key.to_string();
                self.open_umodel_new_element_dialog(parent, kind, window, cx);
            }
            UmlAction::AddMember(kind) => {
                let iface = key.to_string();
                self.open_umodel_new_member_dialog(iface, kind, window, cx);
            }
            UmlAction::AddDependency(to) => {
                self.add_uml_relation(key, &to, "dependency", &text, window, cx);
            }
            UmlAction::AddRealize(to) => {
                self.add_uml_relation(key, &to, "realize", &text, window, cx);
            }
            UmlAction::ChangeRelationTarget(to) => {
                let Some(kind) = self
                    .umodel
                    .as_ref()
                    .and_then(|u| um_layout::info_for_key(&u.doc, key))
                    .map(|i| i.kind)
                    .filter(|k| k == "dependency" || k == "realize")
                else {
                    return;
                };
                let res = umodel_core::ops::set_relation_target(&text, key, &to);
                self.finish_umodel_text(
                    res,
                    format!(
                        "changed {} target -> {}",
                        kind,
                        to.rsplit("::").next().unwrap_or(&to)
                    ),
                    Some(key.to_string()),
                    false,
                    window,
                    cx,
                );
            }
        }
    }

    fn add_uml_relation(
        &mut self,
        from: &str,
        to: &str,
        tag: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from.is_empty() || to.is_empty() {
            return;
        }
        let res = if tag == "realize" {
            umodel_core::ops::add_realize(text, from, to)
        } else {
            umodel_core::ops::add_dependency(text, from, to)
        };
        let new_key = res.as_ref().ok().and_then(|new_text| {
            let doc = um_xml::parse(new_text).ok()?;
            let last = doc.nodes[doc.root]
                .children
                .iter()
                .rev()
                .copied()
                .find(|&c| doc.nodes[c].tag == tag)?;
            Some(umodel_core::node_key(&doc, last))
        });
        self.finish_umodel_text(
            res,
            format!("added {} -> {}", tag, to.rsplit("::").next().unwrap_or(to)),
            new_key,
            false,
            window,
            cx,
        );
    }

    fn open_umodel_new_element_dialog(
        &mut self,
        parent: String,
        kind: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let type_name = kind.clone();
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = name_input.clone();
            let parent_for_ok = parent.clone();
            let kind_for_ok = type_name.clone();
            dialog
                .title(format!("New {}", kind_for_ok))
                .w(px(420.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(if parent_for_ok.is_empty() {
                                    "At model root".to_string()
                                } else {
                                    format!("Inside {}", parent_for_ok)
                                }),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("uml-new-elem-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("uml-new-elem-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = input_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_umodel_element_entry(
                            &parent_for_ok,
                            &kind_for_ok,
                            &name,
                            window,
                            cx,
                        )
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn add_umodel_element_entry(
        &mut self,
        parent: &str,
        kind: &str,
        raw: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw.trim();
        if name.is_empty() {
            self.inspector_fail("name cannot be empty", window, cx);
            return false;
        }
        let Some(text) = self.umodel.as_ref().map(|u| u.text.clone()) else {
            return false;
        };
        let parent_opt = if parent.is_empty() {
            None
        } else {
            Some(parent)
        };
        let res = umodel_core::ops::add_element(&text, parent_opt, kind, name);
        let new_key = if parent.is_empty() {
            name.to_string()
        } else {
            format!("{}::{}", parent, name)
        };
        self.finish_umodel_text(
            res,
            format!("added {} {}", kind, name),
            Some(new_key),
            false,
            window,
            cx,
        )
    }

    fn open_umodel_new_member_dialog(
        &mut self,
        iface: String,
        kind: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let type_name = kind.clone();
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("name"));
        let default_type = if kind == "operation" { "void" } else { "u32" };
        let ty_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("type")
                .default_value(default_type)
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let name_for_ok = name_input.clone();
            let ty_for_ok = ty_input.clone();
            let iface_for_ok = iface.clone();
            let kind_for_ok = type_name.clone();
            dialog
                .title(format!("New {}", kind_for_ok))
                .w(px(440.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("In interface {}", iface_for_ok)),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small))
                        .child(div().text_sm().child("Type"))
                        .child(Input::new(&ty_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("uml-new-member-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("uml-new-member-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = name_for_ok.read(cx).value().trim().to_string();
                    let ty = ty_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_umodel_member_entry(
                            &iface_for_ok,
                            &kind_for_ok,
                            &name,
                            &ty,
                            window,
                            cx,
                        )
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn add_umodel_member_entry(
        &mut self,
        iface: &str,
        kind: &str,
        raw_name: &str,
        raw_type: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw_name.trim();
        let type_name = raw_type.trim();
        if name.is_empty() {
            self.inspector_fail("name cannot be empty", window, cx);
            return false;
        }
        let Some(text) = self.umodel.as_ref().map(|u| u.text.clone()) else {
            return false;
        };
        let res = umodel_core::ops::add_member(&text, iface, kind, name, type_name);
        let new_key = format!("{}::{}:{}", iface, kind, name);
        self.finish_umodel_text(
            res,
            format!("added {} {}: {}", kind, name, type_name),
            Some(new_key),
            false,
            window,
            cx,
        )
    }

    fn finish_umodel_text(
        &mut self,
        res: Result<String, String>,
        status: String,
        new_key: Option<String>,
        clear_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(text) = self.umodel.as_ref().map(|u| u.text.clone()) else {
            return false;
        };
        let new_text = match res {
            Ok(t) => t,
            Err(e) => {
                self.inspector_fail(&e, window, cx);
                return false;
            }
        };
        if new_text != text {
            let parsed = match um_xml::parse(&new_text) {
                Ok(d) => d,
                Err(e) => {
                    self.inspector_fail(&e.to_string(), window, cx);
                    return false;
                }
            };
            let problems = umodel_core::check(&new_text);
            let write_path = self.umodel.as_ref().map(|u| u.path.clone());
            if let Some(u) = self.umodel.as_mut() {
                u.text = new_text.clone();
                u.doc = parsed;
                u.problems = problems;
            }
            if clear_selection {
                self.selection = None;
            } else if let Some(k) = new_key {
                self.selection = Some(k);
            }
            let info = self.current_selection_info();
            self.inspector
                .update(cx, |pane, cx| pane.set_target(info, window, cx));
            match write_path.map(|p| std::fs::write(p, &new_text)) {
                Some(Ok(())) => {
                    self.status = format!("{} · saved", status);
                    self.error = self.umodel.as_ref().and_then(|u| u.first_error());
                    self.dispatch_shell(ShellEvt::SAVED_SIG, window, cx);
                }
                Some(Err(e)) => {
                    self.status = status;
                    self.error = Some(format!("save failed: {}", e));
                    self.dispatch_shell(ShellEvt::EDIT_SIG, window, cx);
                }
                None => {}
            }
        } else {
            let info = self.current_selection_info();
            self.inspector
                .update(cx, |pane, cx| pane.set_target(info, window, cx));
        }
        true
    }

    fn apply_umodel_inspector_op(
        &mut self,
        op: InspectorOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.selection.clone() else {
            return;
        };
        let Some(text) = self.umodel.as_ref().map(|u| u.text.clone()) else {
            return;
        };
        let Some(kind) = self
            .umodel
            .as_ref()
            .and_then(|u| um_layout::info_for_key(&u.doc, &key))
            .map(|i| i.kind)
        else {
            return;
        };
        let status: String;
        let mut new_key: Option<String> = None;
        let clear_selection = false;
        let res = match op {
            InspectorOp::UmodelRename { new_name } => {
                let trimmed = new_name.trim().to_string();
                if trimmed.is_empty() {
                    self.inspector_fail("name cannot be empty", window, cx);
                    return;
                }
                status = format!("renamed UML element -> {}", trimmed);
                new_key = Some(umodel_core::ops::renamed_key(&key, &kind, &trimmed));
                umodel_core::ops::rename_element(&text, &key, &trimmed)
            }
            InspectorOp::UmodelSetKind { kind: new_kind } => {
                status = format!("switched UML element -> {}", new_kind);
                umodel_core::ops::set_element_kind(&text, &key, &new_kind)
            }
            InspectorOp::UmodelSetNote { note } => {
                status = if note.trim().is_empty() {
                    "removed UML note".to_string()
                } else {
                    "updated UML note".to_string()
                };
                umodel_core::ops::set_element_note(&text, &key, &note)
            }
            InspectorOp::UmodelSetInterfaceRole { role } => {
                status = format!("interface role -> {}", role);
                umodel_core::ops::set_interface_role(&text, &key, &role)
            }
            InspectorOp::UmodelSetRelKind { kind } => {
                status = format!("relation kind -> {}", kind);
                umodel_core::ops::set_relation_kind(&text, &key, &kind)
            }
            InspectorOp::UmodelSetRelLabel { label } => {
                status = if label.trim().is_empty() {
                    "removed dependency label".to_string()
                } else {
                    format!("dependency label = {}", label.trim())
                };
                umodel_core::ops::set_relation_label(&text, &key, &label)
            }
            InspectorOp::UmodelSetRelNote { note } => {
                status = if note.trim().is_empty() {
                    "removed dependency note".to_string()
                } else {
                    "updated dependency note".to_string()
                };
                umodel_core::ops::set_element_note(&text, &key, &note)
            }
            InspectorOp::UmodelSetMemberType { type_name } => {
                status = format!("member type -> {}", type_name);
                umodel_core::ops::set_member_type(&text, &key, &type_name)
            }
            InspectorOp::UmodelMove { dir } => {
                status = format!("moved UML node {}", if dir < 0 { "up" } else { "down" });
                new_key = Some(key.clone());
                umodel_core::ops::move_element(&text, &key, dir)
            }
            InspectorOp::UmodelMoveRel { dir } => {
                status = format!("moved dependency {}", if dir < 0 { "up" } else { "down" });
                new_key = Some(key.clone());
                umodel_core::ops::move_dependency(&text, &key, dir)
            }
            _ => return,
        };
        self.finish_umodel_text(res, status, new_key, clear_selection, window, cx);
    }

    fn apply_inspector_op(&mut self, op: InspectorOp, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_inspector_op_ex(op, true, window, cx);
    }

    fn apply_inspector_op_ex(
        &mut self,
        op: InspectorOp,
        reload_fields: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.umodel.is_some() {
            self.apply_umodel_inspector_op(op, window, cx);
            return;
        }
        let Some(info) = self.current_selection_info() else {
            return;
        };
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return;
        };
        let cls = if info.cls.is_empty() {
            None
        } else {
            Some(info.cls.as_str())
        };
        let old_doc = xml::parse(&text).ok();
        let res: Result<Vec<ops::Edit>, ops::OpError>;
        let after: SelectionAfter;
        let status: String;
        let mut added_sm_class: Option<String> = None;

        match op {
            InspectorOp::RenameName { new_name } => {
                let new_name = new_name.trim().to_string();
                if new_name.is_empty() {
                    self.inspector_fail("name cannot be empty", window, cx);
                    return;
                }
                if new_name == info.name {
                    let info = self.current_selection_info();
                    self.inspector
                        .update(cx, |pane, cx| pane.set_target(info, window, cx));
                    return;
                }
                status = format!("renamed {} -> {}", info.name, new_name);
                after = match info.tag.as_str() {
                    "state" => SelectionAfter::Find {
                        tag: "state".to_string(),
                        name: new_name.clone(),
                        cls: Some(info.cls.clone()),
                    },
                    "class" => SelectionAfter::Find {
                        tag: "class".to_string(),
                        name: new_name.clone(),
                        cls: None,
                    },
                    "package" => SelectionAfter::Find {
                        tag: "package".to_string(),
                        name: new_name.clone(),
                        cls: None,
                    },
                    "attribute" | "operation" => SelectionAfter::Find {
                        tag: info.tag.clone(),
                        name: new_name.clone(),
                        cls: Some(info.cls.clone()),
                    },
                    _ => SelectionAfter::Keep,
                };
                res = match info.tag.as_str() {
                    "state" => ops::rename_state(&text, cls, &info.name, &new_name),
                    "class" => ops::rename_class(&text, &info.name, &new_name),
                    "package" => ops::rename_package(&text, &info.name, &new_name),
                    "attribute" | "operation" => {
                        ops::set_attribute(&text, info.line, "name", Some(&new_name))
                    }
                    _ => Err(ops::OpError {
                        msg: format!("rename unsupported for <{}>", info.tag),
                    }),
                };
            }
            InspectorOp::SetSuper { super_state } => {
                status = format!(
                    "reparent {} -> {}",
                    info.state_name,
                    super_state.as_deref().unwrap_or("(top-level)")
                );
                after = SelectionAfter::Keep;
                res = ops::reparent(&text, cls, &info.state_name, super_state.as_deref());
            }
            InspectorOp::SyncStateBlock { kind, content } => {
                status = format!("updated {} of {}", kind, info.state_name);
                after = SelectionAfter::Keep;
                let lines: Vec<String> = content.split('\n').map(String::from).collect();
                res = ops::sync_state_block(&text, cls, &info.state_name, &kind, &lines);
            }
            InspectorOp::SetHistory { history_type } => {
                status = match &history_type {
                    Some(t) => format!("history {} = {}", info.state_name, t),
                    None => format!("history removed from {}", info.state_name),
                };
                after = SelectionAfter::Keep;
                res = ops::set_history(&text, cls, &info.state_name, history_type.as_deref());
            }
            InspectorOp::SetInitialTarget { target } => {
                status = match info.tag.as_str() {
                    "statechart" => format!("top initial -> {}", target),
                    _ => format!("initial -> {}", target),
                };
                after = SelectionAfter::Keep;
                match info.tag.as_str() {
                    "statechart" => {
                        let initial_line = old_doc.as_ref().and_then(|d| {
                            let sc = find_node_by_key(d, &info.id)?;
                            xml::kids(d, sc, "initial")
                                .into_iter()
                                .next()
                                .map(|i| d.nodes[i].line)
                        });
                        res = match initial_line {
                            Some(line) => ops::connect(&text, line, &target, None),
                            None => ops::add_top_initial(&text, cls, &target),
                        };
                    }
                    "state" => {
                        let initial_line = old_doc.as_ref().and_then(|d| {
                            let st = find_node_by_key(d, &info.id)?;
                            xml::kids(d, st, "initial")
                                .into_iter()
                                .next()
                                .map(|i| d.nodes[i].line)
                        });
                        res = match initial_line {
                            Some(line) => ops::connect(&text, line, &target, None),
                            None => ops::add_initial(&text, cls, &info.state_name, &target),
                        };
                    }
                    "initial" => {
                        res = ops::connect(&text, info.line, &target, None);
                    }
                    _ => return,
                }
            }
            InspectorOp::AddTran { trig, target } => {
                let trig = trig.trim().to_string();
                if trig.is_empty() {
                    self.inspector_fail("trigger cannot be empty", window, cx);
                    return;
                }
                status = format!("added tran {} in {}", trig, info.state_name);
                after = SelectionAfter::Keep;
                res = ops::add_tran(&text, cls, &info.state_name, &trig, target.as_deref());
            }
            InspectorOp::AddChildState { name } => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    self.inspector_fail("state name cannot be empty", window, cx);
                    return;
                }
                status = format!("added state {} under {}", name, info.state_name);
                after = SelectionAfter::Find {
                    tag: "state".to_string(),
                    name: name.clone(),
                    cls: Some(info.cls.clone()),
                };
                res = ops::add_state(&text, cls, Some(&info.state_name), &name);
            }
            InspectorOp::MoveState { dir } => {
                status = format!("moved state {}", info.state_name);
                after = SelectionAfter::Keep;
                res = ops::move_state(&text, cls, &info.state_name, dir);
            }
            InspectorOp::SetTrig { trig } => {
                let trig = trig.trim().to_string();
                if trig.is_empty() {
                    self.inspector_fail("trigger cannot be empty", window, cx);
                    return;
                }
                status = format!("set trigger {}", trig);
                let parent = info.id.rsplit_once('/').map(|(p, _)| p.to_string());
                let new_key = match parent {
                    Some(p) => format!("{}/tran:{}", p, trig),
                    None => format!("tran:{}", trig),
                };
                after = SelectionAfter::Exact(Some(new_key));
                res = ops::set_attribute(&text, info.line, "trig", Some(&trig));
            }
            InspectorOp::SyncAction { content } => {
                status = "updated action".to_string();
                after = SelectionAfter::Keep;
                let lines: Vec<String> = content.split('\n').map(String::from).collect();
                res = ops::sync_block_at(&text, info.line, "action", &lines);
            }
            InspectorOp::SyncOpCode { content } => {
                status = "updated operation code".to_string();
                after = SelectionAfter::Keep;
                let lines: Vec<String> = content.split('\n').map(String::from).collect();
                res = ops::sync_block_at(&text, info.line, "code", &lines);
            }
            InspectorOp::SetGuard { guard } => {
                status = "updated guard".to_string();
                after = SelectionAfter::Keep;
                res = ops::set_guard(&text, info.line, &guard);
            }
            InspectorOp::Connect {
                target,
                via_history,
            } => {
                status = match (&target, via_history) {
                    (None, _) => "target cleared (internal)".to_string(),
                    (Some(t), true) => format!("target -> {} (via history)", t),
                    (Some(t), false) => format!("target -> {}", t),
                };
                after = SelectionAfter::Keep;
                res = match target {
                    None => {
                        ops::set_attributes(&text, info.line, &[("target", None), ("via", None)])
                    }
                    Some(t) => ops::connect(
                        &text,
                        info.line,
                        &t,
                        if via_history { Some("history") } else { None },
                    ),
                };
            }
            InspectorOp::AddBranch { guard } => {
                status = if guard.is_some() {
                    "added choice segment".to_string()
                } else {
                    "added else segment".to_string()
                };
                after = SelectionAfter::Keep;
                res = ops::add_branch(&text, info.line, guard.as_deref());
            }
            InspectorOp::MoveBranch { dir } => {
                status = "moved segment".to_string();
                let new_key = if info.tag == "choice" {
                    old_doc.as_ref().and_then(|d| {
                        let node = find_node_by_key(d, &info.id)?;
                        let parent = d.nodes[node].parent?;
                        let parent_key = layout::node_key(d, parent);
                        let choices: Vec<usize> = d.nodes[parent]
                            .children
                            .iter()
                            .copied()
                            .filter(|&c| d.nodes[c].tag == "choice")
                            .collect();
                        let idx = choices.iter().position(|&c| c == node)?;
                        let next = idx as i32 + dir;
                        if next < 0 {
                            return None;
                        }
                        Some(if parent_key.is_empty() {
                            format!("choice#{}", next)
                        } else {
                            format!("{}/choice#{}", parent_key, next)
                        })
                    })
                } else {
                    None
                };
                after = SelectionAfter::Exact(new_key);
                res = ops::move_branch(&text, info.line, dir);
            }
            InspectorOp::MoveTran { dir } => {
                status = "moved transition".to_string();
                after = SelectionAfter::Keep;
                res = ops::move_tran(&text, cls, &info.state_name, info.tran_index, dir);
            }
            InspectorOp::SetType { value } => {
                status = format!("set type {}", value);
                after = SelectionAfter::Keep;
                res = ops::set_attribute(&text, info.line, "type", Some(&value));
            }
            InspectorOp::AddStatechart => {
                status = format!("added statechart to {}", info.name);
                after = SelectionAfter::Keep;
                added_sm_class = Some(info.name.clone());
                res = ops::add_statechart_at(&text, info.line);
            }
            InspectorOp::DeleteMember => {
                status = format!("deleted {}", info.tag);
                after = SelectionAfter::Clear;
                res = ops::delete_model_node(&text, info.line);
            }
            InspectorOp::MoveAttribute { dir } => {
                status = "moved attribute".to_string();
                after = SelectionAfter::Keep;
                res = ops::move_attribute(&text, info.line, dir);
            }
            InspectorOp::SetEvt { evt } => {
                status = "updated event type".to_string();
                after = SelectionAfter::Keep;
                res = ops::set_attribute(&text, info.line, "evt", evt.as_deref());
            }
            InspectorOp::UmodelRename { .. }
            | InspectorOp::UmodelSetKind { .. }
            | InspectorOp::UmodelSetNote { .. }
            | InspectorOp::UmodelSetInterfaceRole { .. }
            | InspectorOp::UmodelSetRelKind { .. }
            | InspectorOp::UmodelSetRelLabel { .. }
            | InspectorOp::UmodelSetRelNote { .. }
            | InspectorOp::UmodelSetMemberType { .. }
            | InspectorOp::UmodelMove { .. }
            | InspectorOp::UmodelMoveRel { .. } => return,
        }

        self.finish_inspector_op(res, after, status, reload_fields, window, cx);
        if let Some(class_name) = added_sm_class {
            self.ensure_sm_window_for_class(&class_name, cx);
            self.refresh_ui(window, cx);
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        let Some(previous) = doc.undo_stack.pop() else {
            self.status = "nothing to undo".to_string();
            self.error = None;
            self.refresh_ui(window, cx);
            return;
        };
        let current = std::mem::replace(&mut doc.text, previous);
        doc.redo_stack.push(current);
        doc.reparse();
        self.status = "undo".to_string();
        self.error = self.doc.as_ref().and_then(|d| d.first_error());
        self.after_text_changed(window, cx);
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        let Some(next) = doc.redo_stack.pop() else {
            self.status = "nothing to redo".to_string();
            self.error = None;
            self.refresh_ui(window, cx);
            return;
        };
        let current = std::mem::replace(&mut doc.text, next);
        doc.undo_stack.push(current);
        doc.reparse();
        self.status = "redo".to_string();
        self.error = self.doc.as_ref().and_then(|d| d.first_error());
        self.after_text_changed(window, cx);
    }

    fn after_text_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let valid = match (&self.doc, &self.selection) {
            (Some(doc), Some(sel)) => {
                find_node_by_key(&doc.doc, sel).is_some() || sel.starts_with("file:")
            }
            _ => true,
        };
        if !valid {
            self.selection = None;
            self.inspector
                .update(cx, |pane, cx| pane.set_target(None, window, cx));
        } else if let Some(sel) = self.selection.clone() {
            if let Some(info) = self.selection_info_for_key(&sel) {
                self.inspector
                    .update(cx, |pane, cx| pane.set_target(Some(info), window, cx));
            }
        }
        let status = self.status.clone();
        self.commit_document_change(status, window, cx);
    }

    fn create_document_at(
        &mut self,
        path: PathBuf,
        is_umodel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    self.status = "create failed".to_string();
                    self.error = Some(format!("cannot create directory: {}", e));
                    self.refresh_ui(window, cx);
                    return false;
                }
            }
        }
        let text = if is_umodel {
            new_umodel_template()
        } else {
            new_model_template()
        };
        if let Err(e) = std::fs::write(&path, &text) {
            self.status = "create failed".to_string();
            self.error = Some(format!("cannot write {}: {}", path.display(), e));
            self.refresh_ui(window, cx);
            return false;
        }
        if self.doc.is_some() || self.umodel.is_some() {
            match Self::spawn_model_process(&path) {
                Ok(()) => {
                    self.status = format!("created {} (opened in new process)", path.display());
                    self.error = None;
                    self.refresh_ui(window, cx);
                    true
                }
                Err(e) => {
                    self.status = "create failed".to_string();
                    self.error = Some(format!(
                        "created {}, but failed to open: {}",
                        path.display(),
                        e
                    ));
                    self.refresh_ui(window, cx);
                    false
                }
            }
        } else {
            self.open_document_path(path, "created", window, cx)
        }
    }

    fn open_document_path(
        &mut self,
        path: PathBuf,
        verb: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                self.status = "open failed".to_string();
                self.error = Some(format!("cannot read {}: {}", path.display(), e));
                self.refresh_ui(window, cx);
                return false;
            }
        };
        if path.extension().and_then(|e| e.to_str()) == Some("umodel") {
            let parsed = match um_xml::parse(&text) {
                Ok(doc) => doc,
                Err(e) => {
                    self.status = "open failed".to_string();
                    self.error = Some(format!("parse error: {}", e));
                    self.refresh_ui(window, cx);
                    return false;
                }
            };
            let problems = umodel_core::check(&text);
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model.umodel")
                .to_string();
            let path_display = path.display().to_string();
            self.doc = None;
            self.umodel = Some(UModelOpen {
                name: name.clone(),
                path,
                path_display,
                text,
                doc: parsed,
                problems,
                folded: HashSet::new(),
            });
            self.selection = None;
            self.inspector
                .update(cx, |pane, cx| pane.set_target(None, window, cx));
            let title = format!("UML — {}", name);
            self.window_space
                .update(cx, |space, cx| space.reset_for_umodel(&title, cx));
            self.status = format!("{} {}", verb, name);
            self.error = self.umodel.as_ref().and_then(|u| u.first_error());
            self.dispatch_shell(ShellEvt::DOCUMENT_OPENED_SIG, window, cx);
            return true;
        }
        let parsed = match xml::parse(&text) {
            Ok(doc) => doc,
            Err(e) => {
                self.status = "open failed".to_string();
                self.error = Some(format!("parse error: {}", e));
                self.refresh_ui(window, cx);
                return false;
            }
        };
        let problems = check::check(&text);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.qmodel")
            .to_string();
        let path_display = path.display().to_string();
        let language = language_from_doc(&parsed);
        let sms: Vec<(String, String)> = sm_infos(&parsed)
            .into_iter()
            .map(|info| (info.id, info.title))
            .collect();
        self.umodel = None;
        self.doc = Some(OpenDoc {
            name: name.clone(),
            path,
            path_display,
            text,
            doc: parsed,
            problems,
            folded: HashSet::new(),
            language,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        });
        self.selection = None;
        self.inspector
            .update(cx, |pane, cx| pane.set_target(None, window, cx));
        self.window_space
            .update(cx, |space, cx| space.reset_for_document(&sms, cx));
        self.status = format!("{} {}", verb, name);
        self.error = self.doc.as_ref().and_then(|d| d.first_error());
        self.dispatch_shell(ShellEvt::DOCUMENT_OPENED_SIG, window, cx);
        true
    }

    fn save_as(
        &mut self,
        dir: PathBuf,
        file_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = if file_name.trim().is_empty() {
            "untitled.qmodel".to_string()
        } else if file_name.ends_with(".qmodel") {
            file_name.trim().to_string()
        } else {
            format!("{}.qmodel", file_name.trim())
        };
        let path = dir.join(&file);
        let Some((text, old_name)) = self
            .doc
            .as_ref()
            .map(|doc| (doc.text.clone(), doc.name.clone()))
        else {
            return;
        };
        if let Err(e) = std::fs::write(&path, &text) {
            self.status = "save as failed".to_string();
            self.error = Some(format!("save as failed: {}", e));
            self.refresh_ui(window, cx);
            return;
        }
        if let Some(doc) = self.doc.as_mut() {
            doc.name = file.clone();
            doc.path = path.clone();
            doc.path_display = path.display().to_string();
        }
        self.status = format!("saved as {} (from {})", path.display(), old_name);
        self.error = None;
        self.dispatch_shell(ShellEvt::SAVE_AS_DONE_SIG, window, cx);
    }

    #[cfg(windows)]
    fn dialog_start_dir(&self) -> PathBuf {
        let absolute = |path: PathBuf| -> PathBuf {
            if path.is_absolute() {
                path
            } else {
                std::env::current_dir()
                    .map(|cwd| cwd.join(&path))
                    .unwrap_or(path)
            }
        };
        let current_path = self
            .doc
            .as_ref()
            .map(|doc| doc.path.clone())
            .or_else(|| self.umodel.as_ref().map(|u| u.path.clone()));
        if let Some(path) = current_path {
            if path.is_file() {
                if let Some(parent) = path.parent() {
                    if parent.is_dir() {
                        return absolute(parent.to_path_buf());
                    }
                }
            }
        }
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let models = cwd.join("models");
        if models.is_dir() {
            return absolute(models);
        }
        if cwd.is_dir() {
            return absolute(cwd);
        }
        windows_default_dir()
    }

    #[cfg(windows)]
    fn open_new_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.dialog_start_dir();
        let Some((path, filter_index)) = crate::winfile::new_model_file(&start) else {
            return;
        };
        let is_umodel = match path.extension().and_then(|e| e.to_str()) {
            Some("umodel") => true,
            Some("qmodel") => false,
            _ => filter_index == 2,
        };
        let raw_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("new_model");
        let name = match model_file_name(raw_name, is_umodel) {
            Ok(name) => name,
            Err(e) => {
                self.status = "create failed".to_string();
                self.error = Some(e);
                self.refresh_ui(window, cx);
                return;
            }
        };
        let path = path.with_file_name(name);
        self.create_document_at(path, is_umodel, window, cx);
    }

    #[cfg(not(windows))]
    fn open_new_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.status = "create failed".to_string();
        self.error = Some("New model uses the Windows file dialog".to_string());
        self.refresh_ui(window, cx);
    }

    fn spawn_model_process(path: &Path) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {}", e))?;
        std::process::Command::new(exe)
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("spawn failed: {}", e))
    }

    fn open_model_request(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.doc.is_some() || self.umodel.is_some() {
            match Self::spawn_model_process(&path) {
                Ok(()) => {
                    self.status = format!("opened {} in new process", path.display());
                    self.error = None;
                    self.refresh_ui(window, cx);
                    true
                }
                Err(e) => {
                    self.status = "open failed".to_string();
                    self.error = Some(e);
                    self.refresh_ui(window, cx);
                    false
                }
            }
        } else {
            self.open_document_path(path, "opened", window, cx)
        }
    }

    pub fn open_startup_model(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_document_path(path, "opened", window, cx);
    }

    fn open_open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let start = self.dialog_start_dir();
            if let Some(path) = crate::winfile::open_file(&start) {
                let _ = self.open_model_request(path, window, cx);
            }
        }
        #[cfg(not(windows))]
        {
            self.prompt_open_path(window, cx);
        }
    }

    #[cfg(not(windows))]
    fn prompt_open_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let initial = self
            .doc
            .as_ref()
            .map(|doc| doc.path_display.clone())
            .unwrap_or_else(|| {
                self.umodel
                    .as_ref()
                    .map(|u| u.path_display.clone())
                    .unwrap_or_else(|| "models/model.qmodel".to_string())
            });
        let path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("models/model.qmodel")
                .default_value(initial)
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = path_input.clone();
            dialog
                .title("Open model")
                .w(px(480.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("Path to .qmodel / .umodel"),
                        )
                        .child(Input::new(&path_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("open-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("open-ok")
                                .with_size(Size::Small)
                                .label("Open")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let raw = input_for_ok.read(cx).value().trim().to_string();
                    if raw.is_empty() {
                        return false;
                    }
                    let path = PathBuf::from(raw);
                    weak.update(cx, |this, cx| this.open_model_request(path, window, cx))
                        .unwrap_or(false)
                })
        });
    }

    fn open_save_as_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let start = self.dialog_start_dir();
            let initial = self
                .doc
                .as_ref()
                .map(|doc| doc.name.clone())
                .unwrap_or_else(|| "model.qmodel".to_string());
            if let Some(path) = crate::winfile::save_file(&start, &initial, "Save .qmodel") {
                let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let file = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("model.qmodel")
                    .to_string();
                self.save_as(dir, file, window, cx);
            }
        }
        #[cfg(not(windows))]
        {
            self.prompt_save_as_path(window, cx);
        }
    }

    #[cfg(not(windows))]
    fn prompt_save_as_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let initial = self
            .doc
            .as_ref()
            .map(|doc| doc.path_display.clone())
            .unwrap_or_else(|| "models/model.qmodel".to_string());
        let path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("models/model.qmodel")
                .default_value(initial)
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = path_input.clone();
            dialog
                .title("Save As")
                .w(px(480.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child("Target .qmodel path"),
                        )
                        .child(Input::new(&path_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("saveas-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("saveas-save")
                                .with_size(Size::Small)
                                .label("Save")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let raw = input_for_ok.read(cx).value().trim().to_string();
                    if raw.is_empty() {
                        return false;
                    }
                    let path = PathBuf::from(raw);
                    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                    let file = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("model.qmodel")
                        .to_string();
                    let _ = weak.update(cx, |this, cx| {
                        this.save_as(dir, file, window, cx);
                    });
                    true
                })
        });
    }

    fn open_add_top_state_dialog(
        &mut self,
        sc_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cls) = self.doc.as_ref().and_then(|doc| {
            let info = hsm_selection_info(&doc.doc, &sc_key)?;
            if info.tag != "statechart" {
                return None;
            }
            Some(info.cls)
        }) else {
            return;
        };
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("StateName"));
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = name_input.clone();
            let cls_for_ok = cls.clone();
            dialog
                .title("New top-level state")
                .w(px(420.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("In state machine {}", cls_for_ok)),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("new-top-state-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("new-top-state-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = input_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_top_state_entry(&cls_for_ok, &name, window, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn add_top_state_entry(
        &mut self,
        cls: &str,
        raw_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw_name.trim();
        if name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("state name cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::add_state(&text, Some(cls), None, name);
        let status = format!("added state {}", name);
        self.finish_outline_add(
            res,
            status,
            SelectionAfter::Find {
                tag: "state".to_string(),
                name: name.to_string(),
                cls: Some(cls.to_string()),
            },
            window,
            cx,
        )
    }

    fn apply_top_initial(
        &mut self,
        key: &str,
        target: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self
            .doc
            .as_ref()
            .and_then(|doc| hsm_selection_info(&doc.doc, key))
        else {
            return;
        };
        if !matches!(info.tag.as_str(), "statechart" | "initial") {
            return;
        }
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return;
        };
        let cls = if info.cls.is_empty() {
            None
        } else {
            Some(info.cls.as_str())
        };
        let initial_line = if info.tag == "initial" {
            Some(info.line)
        } else {
            self.doc.as_ref().and_then(|doc| {
                let sc = find_node_by_key(&doc.doc, key)?;
                xml::kids(&doc.doc, sc, "initial")
                    .into_iter()
                    .next()
                    .map(|i| doc.doc.nodes[i].line)
            })
        };
        let res = match initial_line {
            Some(line) => ops::connect(&text, line, target, None),
            None => ops::add_top_initial(&text, cls, target),
        };
        let status = format!("top initial -> {}", target);
        self.finish_inspector_op(
            res,
            SelectionAfter::Exact(Some(key.to_string())),
            status,
            true,
            window,
            cx,
        );
    }

    fn delete_hsm_by_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self
            .doc
            .as_ref()
            .and_then(|doc| hsm_selection_info(&doc.doc, key))
        else {
            return;
        };
        self.select(key.to_string(), window, cx);
        self.delete_hsm_node(&info, window, cx);
    }

    fn delete_hsm_node(
        &mut self,
        info: &SelectionInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return;
        };
        let cls = if info.cls.is_empty() {
            None
        } else {
            Some(info.cls.as_str())
        };
        let (res, status) = match info.tag.as_str() {
            "state" => (
                ops::delete_state(&text, cls, &info.state_name),
                format!("deleted state {}", info.state_name),
            ),
            "tran" => (
                ops::delete_tran(&text, cls, &info.state_name, &info.trig, info.nth),
                format!("deleted tran {}", info.trig),
            ),
            "choice" | "else" => (
                ops::delete_branch(&text, info.line),
                "deleted segment".to_string(),
            ),
            "history" => (
                ops::set_history(&text, cls, &info.state_name, None),
                format!("history removed from {}", info.state_name),
            ),
            "initial" => {
                if info.state_name.is_empty() {
                    return;
                }
                (
                    ops::delete_block(&text, cls, &info.state_name, "initial"),
                    format!("deleted initial of {}", info.state_name),
                )
            }
            "entry" | "exit" => (
                ops::delete_block(&text, cls, &info.state_name, &info.tag),
                format!("deleted {} of {}", info.tag, info.state_name),
            ),
            _ => return,
        };
        self.finish_inspector_op(res, SelectionAfter::Clear, status, true, window, cx);
    }

    fn open_new_package_dialog(
        &mut self,
        parent_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent_label = if parent_key.is_empty() {
            "model root".to_string()
        } else {
            self.selection_info_for_key(&parent_key)
                .filter(|info| info.tag == "package")
                .map(|info| format!("package {}", info.name))
                .unwrap_or_else(|| parent_key.clone())
        };
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("PackageName"));
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = name_input.clone();
            let parent_for_ok = parent_key.clone();
            dialog
                .title("New package")
                .w(px(420.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("In {}", parent_label)),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("new-pkg-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("new-pkg-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = input_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_package_entry(&parent_for_ok, &name, window, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn open_new_class_dialog(
        &mut self,
        package_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let package_label = self
            .selection_info_for_key(&package_key)
            .filter(|info| info.tag == "package")
            .map(|info| info.name)
            .unwrap_or_else(|| package_key.clone());
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("ClassName"));
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = name_input.clone();
            let package_for_ok = package_key.clone();
            dialog
                .title("New class")
                .w(px(420.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("In package {}", package_label)),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("new-class-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("new-class-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = input_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_class_entry(&package_for_ok, &name, window, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn open_new_attribute_dialog(
        &mut self,
        class_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let class_label = self
            .selection_info_for_key(&class_key)
            .filter(|info| info.tag == "class")
            .map(|info| info.name)
            .unwrap_or_else(|| class_key.clone());
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("name"));
        let type_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("type (e.g. bool)")
                .default_value("bool")
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let name_for_ok = name_input.clone();
            let type_for_ok = type_input.clone();
            let class_for_ok = class_key.clone();
            dialog
                .title("New attribute")
                .w(px(420.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("In class {}", class_label)),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small))
                        .child(div().text_sm().child("Type"))
                        .child(Input::new(&type_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("new-attr-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("new-attr-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = name_for_ok.read(cx).value().trim().to_string();
                    let type_name = type_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_attribute_entry(&class_for_ok, &name, &type_name, window, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn open_new_operation_dialog(
        &mut self,
        class_key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let class_label = self
            .selection_info_for_key(&class_key)
            .filter(|info| info.tag == "class")
            .map(|info| info.name)
            .unwrap_or_else(|| class_key.clone());
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("OperationName"));
        let type_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("return type (e.g. void)")
                .default_value("void")
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let name_for_ok = name_input.clone();
            let type_for_ok = type_input.clone();
            let class_for_ok = class_key.clone();
            dialog
                .title("New operation")
                .w(px(420.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("In class {}", class_label)),
                        )
                        .child(div().text_sm().child("Name"))
                        .child(Input::new(&name_input).w_full().with_size(Size::Small))
                        .child(div().text_sm().child("Return type"))
                        .child(Input::new(&type_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("new-op-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("new-op-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let name = name_for_ok.read(cx).value().trim().to_string();
                    let type_name = type_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_operation_entry(&class_for_ok, &name, &type_name, window, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn finish_outline_edit(
        &mut self,
        res: Result<Vec<ops::Edit>, ops::OpError>,
        failure: &str,
        status: String,
        after: SelectionAfter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let edits = match res {
            Ok(edits) => edits,
            Err(err) => {
                self.status = failure.to_string();
                self.error = Some(err.msg);
                self.refresh_ui(window, cx);
                return false;
            }
        };
        let Some(old_text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let applied = match ops::apply(&old_text, &edits) {
            Ok(applied) => applied,
            Err(err) => {
                self.status = failure.to_string();
                self.error = Some(err.msg);
                self.refresh_ui(window, cx);
                return false;
            }
        };
        if let Some(doc) = self.doc.as_mut() {
            doc.undo_stack.push(old_text);
            doc.redo_stack.clear();
            doc.text = applied.text;
            doc.reparse();
        }
        self.selection = match after {
            SelectionAfter::Clear => None,
            SelectionAfter::Keep => self.selection.clone(),
            SelectionAfter::Find { tag, name, cls } => self
                .doc
                .as_ref()
                .and_then(|doc| find_key_for_element(&doc.doc, &tag, &name, cls.as_deref())),
            SelectionAfter::Exact(id) => id,
        };
        let info = self.current_selection_info();
        self.inspector
            .update(cx, |pane, cx| pane.set_target(info, window, cx));
        self.commit_document_change(status, window, cx);
        true
    }

    fn finish_outline_add(
        &mut self,
        res: Result<Vec<ops::Edit>, ops::OpError>,
        status: String,
        after: SelectionAfter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.finish_outline_edit(res, "add failed", status, after, window, cx)
    }

    fn add_package_entry(
        &mut self,
        parent_key: &str,
        raw_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw_name.trim();
        if name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("package name cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let parent_line = if parent_key.is_empty() {
            None
        } else {
            let Some(info) = self.selection_info_for_key(parent_key) else {
                self.status = "add failed".to_string();
                self.error = Some("parent package not found".to_string());
                self.refresh_ui(window, cx);
                return false;
            };
            if info.tag != "package" {
                self.status = "add failed".to_string();
                self.error = Some("select a package".to_string());
                self.refresh_ui(window, cx);
                return false;
            }
            Some(info.line)
        };
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::add_package_at(&text, parent_line, name);
        let status = format!("added package {}", name);
        self.finish_outline_add(
            res,
            status,
            SelectionAfter::Find {
                tag: "package".to_string(),
                name: name.to_string(),
                cls: None,
            },
            window,
            cx,
        )
    }

    fn add_class_entry(
        &mut self,
        package_key: &str,
        raw_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw_name.trim();
        if name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("class name cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let Some(info) = self
            .selection_info_for_key(package_key)
            .filter(|info| info.tag == "package")
        else {
            self.status = "add failed".to_string();
            self.error = Some("select a package".to_string());
            self.refresh_ui(window, cx);
            return false;
        };
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::add_class_at(&text, info.line, name);
        let status = format!("added class {}", name);
        self.finish_outline_add(
            res,
            status,
            SelectionAfter::Find {
                tag: "class".to_string(),
                name: name.to_string(),
                cls: None,
            },
            window,
            cx,
        )
    }

    fn add_attribute_entry(
        &mut self,
        class_key: &str,
        raw_name: &str,
        raw_type: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw_name.trim();
        let type_name = raw_type.trim();
        if name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("attribute name cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        if type_name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("attribute type cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let Some(info) = self
            .selection_info_for_key(class_key)
            .filter(|info| info.tag == "class")
        else {
            self.status = "add failed".to_string();
            self.error = Some("select a class".to_string());
            self.refresh_ui(window, cx);
            return false;
        };
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::add_attribute_at(&text, info.line, name, type_name);
        let status = format!("added attribute {}: {}", name, type_name);
        self.finish_outline_add(
            res,
            status,
            SelectionAfter::Find {
                tag: "attribute".to_string(),
                name: name.to_string(),
                cls: Some(info.name),
            },
            window,
            cx,
        )
    }

    fn add_operation_entry(
        &mut self,
        class_key: &str,
        raw_name: &str,
        raw_type: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw_name.trim();
        let type_name = raw_type.trim();
        if name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("operation name cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        if type_name.is_empty() {
            self.status = "add failed".to_string();
            self.error = Some("operation type cannot be empty".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let Some(info) = self
            .selection_info_for_key(class_key)
            .filter(|info| info.tag == "class")
        else {
            self.status = "add failed".to_string();
            self.error = Some("select a class".to_string());
            self.refresh_ui(window, cx);
            return false;
        };
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::add_operation_at(&text, info.line, name, type_name);
        let status = format!("added operation {}: {}", name, type_name);
        self.finish_outline_add(
            res,
            status,
            SelectionAfter::Find {
                tag: "operation".to_string(),
                name: name.to_string(),
                cls: Some(info.name),
            },
            window,
            cx,
        )
    }

    fn add_statechart_entry(
        &mut self,
        class_key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(info) = self
            .selection_info_for_key(class_key)
            .filter(|info| info.tag == "class")
        else {
            self.status = "add failed".to_string();
            self.error = Some("select a class".to_string());
            self.refresh_ui(window, cx);
            return false;
        };
        if info.has_statechart {
            self.status = "add failed".to_string();
            self.error = Some("class already has a statechart".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::add_statechart_at(&text, info.line);
        let status = format!("added statechart to {}", info.name);
        let ok = self.finish_outline_add(res, status, SelectionAfter::Keep, window, cx);
        if ok {
            self.ensure_sm_window_for_class(&info.name, cx);
            self.refresh_ui(window, cx);
        }
        ok
    }

    fn ensure_sm_window_for_class(&mut self, class_name: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let Some(cn) = class_node_by_name(&doc.doc, class_name) else {
            return;
        };
        let Some(sc) = xml::kids(&doc.doc, cn, "statechart").into_iter().next() else {
            return;
        };
        let id = layout::node_key(&doc.doc, sc);
        let title = sm_title(&doc.doc, cn, sc);
        self.window_space
            .update(cx, |space, cx| space.ensure_sm_window(&id, &title, cx));
    }

    fn delete_model_entry(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(info) = self.selection_info_for_key(key) else {
            self.status = "delete failed".to_string();
            self.error = Some("model element not found".to_string());
            self.refresh_ui(window, cx);
            return false;
        };
        if !matches!(
            info.tag.as_str(),
            "package" | "class" | "statechart" | "attribute" | "operation"
        ) {
            self.status = "delete failed".to_string();
            self.error =
                Some("select a package, class, statechart, attribute, or operation".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let Some(text) = self.doc.as_ref().map(|d| d.text.clone()) else {
            return false;
        };
        let res = ops::delete_model_node(&text, info.line);
        let status = format!("deleted {} {}", info.tag, info.name);
        self.finish_outline_edit(
            res,
            "delete failed",
            status,
            SelectionAfter::Clear,
            window,
            cx,
        )
    }

    fn open_generated_entry_dialog(
        &mut self,
        parent: String,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = if is_dir {
            "New generated folder"
        } else {
            "New generated file"
        };
        let placeholder = if is_dir {
            "folder name"
        } else {
            "file name (e.g. foo.rs)"
        };
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let weak = cx.entity().downgrade();
        let target_label = if parent.is_empty() {
            "model root".to_string()
        } else {
            parent.clone()
        };
        window.open_dialog(cx, move |dialog, _window, cx| {
            let weak = weak.clone();
            let input_for_ok = name_input.clone();
            let parent_for_ok = parent.clone();
            dialog
                .title(title)
                .w(px(460.0))
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("Target: {} (mock)", target_label)),
                        )
                        .child(Input::new(&name_input).w_full().with_size(Size::Small)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("gen-entry-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("gen-entry-create")
                                .with_size(Size::Small)
                                .label("Create")
                                .primary()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let raw = input_for_ok.read(cx).value().trim().to_string();
                    weak.update(cx, |this, cx| {
                        this.add_generated_entry(&parent_for_ok, &raw, is_dir, window, cx)
                    })
                    .unwrap_or(false)
                })
        });
    }

    fn add_generated_entry(
        &mut self,
        parent: &str,
        raw: &str,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = raw.trim();
        if name.is_empty() || name.starts_with('/') || name.contains('\\') {
            self.status = "add failed".to_string();
            self.error =
                Some("name must be non-empty, relative, and use '/' separators".to_string());
            self.refresh_ui(window, cx);
            return false;
        }
        let mut full = format!("{}{}", parent, name.trim_start_matches("./"));
        while full.contains("//") {
            full = full.replace("//", "/");
        }
        if is_dir {
            full = format!("{}/", full.trim_end_matches('/'));
        } else {
            full = full.trim_end_matches('/').to_string();
        }
        let Some(text) = self.doc.as_ref().map(|doc| doc.text.clone()) else {
            return false;
        };
        let res = if is_dir {
            ops::add_folder(&text, &full)
        } else {
            ops::add_file(&text, &full, &[])
        };
        let edits = match res {
            Ok(edits) => edits,
            Err(err) => {
                self.status = "add failed".to_string();
                self.error = Some(err.msg.clone());
                self.refresh_ui(window, cx);
                return false;
            }
        };
        let applied = match ops::apply(&text, &edits) {
            Ok(applied) => applied,
            Err(err) => {
                self.status = "add failed".to_string();
                self.error = Some(err.msg.clone());
                self.refresh_ui(window, cx);
                return false;
            }
        };
        if let Some(doc) = self.doc.as_mut() {
            doc.undo_stack.push(text);
            doc.redo_stack.clear();
            doc.text = applied.text;
            doc.reparse();
        }
        let status = format!(
            "added generated {} {}",
            if is_dir { "folder" } else { "file" },
            full
        );
        self.commit_document_change(status, window, cx);
        true
    }

    fn delete_generated_entry(
        &mut self,
        target: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (is_dir, path) = if let Some(p) = target.strip_prefix("file:") {
            (p.ends_with('/'), p.to_string())
        } else if let Some(p) = target.strip_prefix("dir:") {
            (true, p.to_string())
        } else {
            return;
        };
        let prefix = path.trim_end_matches('/').to_string();
        let Some(initial_text) = self.doc.as_ref().map(|doc| doc.text.clone()) else {
            return;
        };
        let mut text = initial_text.clone();
        let mut removed = 0usize;
        loop {
            let Ok(doc) = xml::parse(&text) else {
                break;
            };
            let found = xml::kids(&doc, doc.root, "file").into_iter().find(|&f| {
                let p = xml::attr(&doc, f, "path").unwrap_or("");
                if is_dir {
                    let tp = p.trim_end_matches('/');
                    tp == prefix || tp.starts_with(&format!("{}/", prefix))
                } else {
                    p == path
                }
            });
            let Some(f) = found else {
                break;
            };
            let line = doc.nodes[f].line;
            let edits = match ops::delete_file(&text, line) {
                Ok(edits) => edits,
                Err(_) => break,
            };
            let applied = match ops::apply(&text, &edits) {
                Ok(applied) => applied,
                Err(_) => break,
            };
            text = applied.text;
            removed += 1;
        }
        let kind = if is_dir { "folder" } else { "file" };
        if removed == 0 {
            self.status = format!("nothing removed for generated {} {}", kind, path);
            self.error = Some(format!("no entry matched {}", path));
            self.refresh_ui(window, cx);
            return;
        }
        if let Some(doc) = self.doc.as_mut() {
            doc.undo_stack.push(initial_text);
            doc.redo_stack.clear();
            doc.text = text;
            doc.reparse();
        }

        let selection_affected = self
            .selection
            .as_deref()
            .map(|sel| {
                if sel == target {
                    return true;
                }
                if is_dir {
                    let sub = format!("{}/", prefix);
                    let rest = sel
                        .strip_prefix("file:")
                        .or_else(|| sel.strip_prefix("dir:"))
                        .unwrap_or("");
                    rest.trim_end_matches('/') == prefix || rest.starts_with(&sub)
                } else {
                    false
                }
            })
            .unwrap_or(false);
        if selection_affected {
            self.selection = None;
            self.inspector
                .update(cx, |pane, cx| pane.set_target(None, window, cx));
        }
        self.window_space.update(cx, |space, cx| {
            space.remove_file_views_under(&prefix, is_dir, cx);
        });
        let status = format!("removed generated {} {}", kind, path);
        self.commit_document_change(status, window, cx);
    }

    fn open_discard_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let weak = weak.clone();
            dialog
                .title("Discard changes?")
                .w(px(420.0))
                .child(
                    div()
                        .text_sm()
                        .child("The document has unsaved edits. Discard them?"),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("discard-cancel")
                                .with_size(Size::Small)
                                .label("Cancel")
                                .on_click(|_, window, cx| dialog_cancel(window, cx)),
                        )
                        .child(
                            Button::new("discard-ok")
                                .with_size(Size::Small)
                                .label("Discard")
                                .danger()
                                .on_click(|_, window, cx| dialog_confirm(window, cx)),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.dispatch_shell(ShellEvt::DISCARD_DOCUMENT_SIG, window, cx);
                    });
                    true
                })
        });
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let split = h_resizable("workspace-main-split")
            .child(
                resizable_panel()
                    .size(px(210.0))
                    .fixed()
                    .child(self.explorer.clone()),
            )
            .child(
                resizable_panel()
                    .size(px(310.0))
                    .fixed()
                    .child(self.inspector.clone()),
            )
            .child(resizable_panel().child(self.window_space.clone()));

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.on_key_down(event, window, cx);
            }))
            .child(self.toolbar.clone())
            .child(div().flex_1().min_h(px(0.0)).w_full().child(split))
            .child(self.status_bar.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        codegen_language, find_key_for_element, generate_model_files, hsm_selection_info,
        language_from_doc, model_file_name, model_outline, new_model_template, new_umodel_template,
        sm_infos, umodel_outline, umodel_selection_info,
    };
    use crate::components::explorer_pane::NodeKind;
    use qmodel_core::codegen::Language;
    use qmodel_core::xml::Severity;
    use qmodel_core::{check, layout, ops, xml};
    use std::collections::HashSet;

    #[test]
    fn gui_generate_writes_files_readonly_and_validates_paths() {
        let dir = std::env::temp_dir().join(format!("sm_hub_gen_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C" super="QHsm">

<attribute name="hsm_" type="SM_Hsm" visibility="private"/>

<statechart>
    <initial target="a"/>

<state name="a"/>
</statechart>
</class>
</package>

<file path="out/c.c"><text><![CDATA[
$define_sm${P::C}
]]></text></file>
</model>
"#;
        assert_eq!(codegen_language("C"), Some(Language::C));
        assert_eq!(codegen_language("Rust"), Some(Language::Rust));
        assert_eq!(codegen_language("TypeScript"), None);
        let n = generate_model_files(model, Language::C, &dir).unwrap();
        assert_eq!(n, 1);
        let p = dir.join("out/c.c");
        let content = std::fs::read_to_string(&p).unwrap();
        assert!(content.contains("C_TOP_initial_"), "{}", content);
        assert!(std::fs::metadata(&p).unwrap().permissions().readonly());
        // Second run clears read-only, rewrites, and restores read-only.
        assert_eq!(generate_model_files(model, Language::C, &dir).unwrap(), 1);
        assert!(std::fs::metadata(&p).unwrap().permissions().readonly());
        assert_eq!(
            generate_model_files(model, Language::Rust, &dir).unwrap(),
            1
        );
        let rust = std::fs::read_to_string(&p).unwrap();
        assert!(rust.contains("impl HsmTrait for C"), "{}", rust);
        assert!(std::fs::metadata(&p).unwrap().permissions().readonly());
        let bad = model.replace("out/c.c", "/tmp/evil.c");
        let err = generate_model_files(&bad, Language::C, &dir).unwrap_err();
        assert!(err.contains("invalid output path"), "{}", err);
        let _ = super::clear_readonly(&p);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn architecture_umodel_parses_outlines_and_selects() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../models/architecture.umodel"
        );
        let text = std::fs::read_to_string(path).expect("read umodel");
        assert!(
            umodel_core::check(&text)
                .iter()
                .all(|p| p.sev != umodel_core::xml::Severity::Error),
            "{:?}",
            umodel_core::check(&text)
        );
        let doc = umodel_core::xml::parse(&text).expect("parse");
        let outline = umodel_outline(&doc);
        let pkg = outline
            .iter()
            .find(|n| n.label == "SmHub")
            .expect("SmHub package");
        assert_eq!(pkg.kind, Some(NodeKind::Package));
        let core = pkg
            .children
            .iter()
            .find(|n| n.label == "Core")
            .expect("Core subsystem");
        assert_eq!(core.kind, Some(NodeKind::Subsystem));
        assert!(core.children.iter().any(|n| n.label == "Workspace"));
        let store = core
            .children
            .iter()
            .find(|n| n.label == "DocumentStore")
            .expect("DocumentStore component");
        let doc_iface = store
            .children
            .iter()
            .find(|n| n.label == "IDocument")
            .expect("IDocument interface");
        assert!(doc_iface.children.iter().any(|n| n.label == "path"));
        assert!(
            doc_iface
                .children
                .iter()
                .any(|n| n.label.starts_with("open"))
        );
        assert!(store.children.iter().any(|n| n.label == "ICodec"));
        let info = umodel_selection_info(&doc, "SmHub::Core::Workspace").expect("workspace info");
        assert_eq!(info.tag, "umodel");
        assert_eq!(info.type_name, "component");
        assert_eq!(info.name, "Workspace");
        assert!(
            info.action.contains("one model per process"),
            "{:?}",
            info.action
        );
        let iface = umodel_selection_info(&doc, "SmHub::Core::DocumentStore::IDocument")
            .expect("interface info");
        assert_eq!(iface.tag, "umodel");
        assert_eq!(iface.type_name, "interface");
        assert_eq!(iface.umodel_role, "provides");
        let rel_info = umodel_selection_info(&doc, "dependency#0").expect("dependency info");
        assert_eq!(rel_info.tag, "umodel_rel");
        assert_eq!(rel_info.type_name, "dependency");
        let lay = umodel_core::layout::layout(&doc, &HashSet::new());
        assert_eq!(lay.rows.len(), 27);
        assert_eq!(lay.links.len(), 7);
        assert!(
            lay.rows
                .iter()
                .any(|r| r.kind == umodel_core::layout::RowKind::Realize)
        );
        let rel_info2 = umodel_selection_info(&doc, "realize#0").expect("realize info");
        assert_eq!(rel_info2.tag, "umodel_rel");
        assert_eq!(rel_info2.type_name, "realize");
        assert!(
            lay.rows
                .iter()
                .any(|r| r.kind == umodel_core::layout::RowKind::Dependency)
        );
        assert!(lay.rows.iter().any(|r| {
            r.kind == umodel_core::layout::RowKind::Interface
                && r.label == "ICodec"
                && r.role == Some(umodel_core::layout::InterfaceRole::Requires)
        }));
    }

    #[test]
    fn statechart_info_lists_all_states_for_top_initial() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../models/shell_flow.qmodel"
        );
        let text = std::fs::read_to_string(path).expect("read model");
        let doc = xml::parse(&text).expect("parse");
        let lay = layout::layout(&doc, &HashSet::new(), false, false);
        let sc_row = lay
            .rows
            .iter()
            .find(|r| r.kind == qmodel_core::layout::RowKind::Statechart)
            .expect("statechart row");
        let info = hsm_selection_info(&doc, &sc_row.key).expect("statechart info");
        assert_eq!(info.tag, "statechart");
        assert!(info.has_initial);
        assert_eq!(info.initial_target, "no_document");
        assert!(info.initial_targets.contains(&"dirty".to_string()));
        assert!(info.initial_targets.contains(&"document_open".to_string()));
        let initial_line = xml::kids(&doc, sc_row.node, "initial")
            .into_iter()
            .next()
            .map(|i| doc.nodes[i].line)
            .expect("top initial");
        let edits = ops::connect(&text, initial_line, "dirty", None).expect("connect nested");
        let applied = ops::apply(&text, &edits).expect("apply").text;
        assert!(applied.contains("<initial target=\"dirty\"/>"));
        assert!(
            check::check(&applied)
                .iter()
                .all(|p| p.sev != Severity::Error)
        );
    }

    #[test]
    fn operation_info_exposes_code_for_inspector() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C">

<operation name="foo" type="int" visibility="public">
    <code><![CDATA[
return 42;
    ]]></code>
</operation>

</class>
</package>

</model>
"#;
        let doc = xml::parse(text).expect("parse");
        let lay = layout::layout(&doc, &HashSet::new(), false, false);
        let row = lay
            .rows
            .iter()
            .find(|r| r.kind == qmodel_core::layout::RowKind::Operation)
            .expect("operation row");
        let info = hsm_selection_info(&doc, &row.key).expect("operation info");
        assert_eq!(info.tag, "operation");
        assert_eq!(info.name, "foo");
        assert_eq!(info.type_name, "int");
        assert!(info.op_code.contains("return 42;"), "{:?}", info.op_code);
    }

    #[test]
    fn repo_model_parses_and_outlines() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../models/shell_flow.qmodel"
        );
        let text = std::fs::read_to_string(path).expect("read model");
        let doc = xml::parse(&text).expect("parse");
        let problems = check::check(&text);
        assert!(problems.iter().all(|p| p.sev != Severity::Error));
        let outline = model_outline(&doc);
        assert!(!outline.is_empty());
        assert!(
            outline
                .iter()
                .any(|n| n.kind == Some(NodeKind::Package) && n.meta.as_deref() == Some("package"))
        );
        assert!(
            outline[0]
                .children
                .iter()
                .any(|c| c.kind == Some(NodeKind::Class))
        );
        let lay = layout::layout(&doc, &HashSet::new(), false, false);
        let state_row = lay
            .rows
            .iter()
            .find(|r| doc.nodes[r.node].tag == "state")
            .expect("state row");
        let info = hsm_selection_info(&doc, &state_row.key).expect("info");
        assert_eq!(info.tag, "state");
        assert!(info.editable_name);
    }

    #[test]
    fn inspector_info_populates_hsm_fields() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../models/shell_flow.qmodel"
        );
        let text = std::fs::read_to_string(path).expect("read model");
        let doc = xml::parse(&text).expect("parse");
        let lay = layout::layout(&doc, &HashSet::new(), false, false);
        let state_row = lay
            .rows
            .iter()
            .find(|r| {
                doc.nodes[r.node].tag == "state" && xml::attr(&doc, r.node, "name") == Some("dirty")
            })
            .expect("dirty state row");
        let info = hsm_selection_info(&doc, &state_row.key).expect("state info");
        assert_eq!(info.tag, "state");
        assert_eq!(info.super_name, "document_open");
        assert!(info.super_options.contains(&"(top-level)".to_string()));
        assert!(!info.super_options.contains(&"dirty".to_string()));

        let tran_row = lay
            .rows
            .iter()
            .find(|r| {
                doc.nodes[r.node].tag == "tran"
                    && xml::attr(&doc, r.node, "target") == Some("dirty")
            })
            .expect("EDIT tran row");
        let tran = hsm_selection_info(&doc, &tran_row.key).expect("tran info");
        assert_eq!(tran.tag, "tran");
        assert_eq!(tran.trig, "EDIT");
        assert_eq!(tran.target, "dirty");
        assert_eq!(tran.state_name, "clean");
    }

    #[test]
    fn scoped_sm_layout_and_outline_split_by_class() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="Alpha">

    <attribute name="x" type="u32" visibility="private"/>

<statechart evt="Evt">
    <initial target="a"/>

<state name="a">
    <tran trig="GO" target="b"/>
</state>

<state name="b"/>
</statechart>
</class>

<class name="Beta">

<statechart>
    <initial target="x"/>

<state name="x"/>
</statechart>
</class>
</package>

</model>
"#;
        let parsed = xml::parse(text).expect("parse");
        let infos = sm_infos(&parsed);
        assert_eq!(infos.len(), 2);
        assert!(infos[0].title.contains("Alpha"));
        assert!(infos[1].title.contains("Beta"));
        let outline = model_outline(&parsed);
        let pkg = &outline[0];
        assert_eq!(pkg.label, "P");
        let alpha = pkg
            .children
            .iter()
            .find(|c| c.kind == Some(NodeKind::Class) && c.label == "Alpha")
            .expect("Alpha node");
        assert!(alpha.children.iter().any(|c| {
            c.kind == Some(NodeKind::Attribute)
                && c.label == "x"
                && c.meta.as_deref() == Some("u32")
        }));
        let sm = alpha
            .children
            .iter()
            .find(|c| c.kind == Some(NodeKind::Statechart))
            .expect("SM leaf");
        assert_eq!(sm.label, "SM");
        assert_eq!(sm.meta.as_deref(), Some("Evt"));
        assert!(
            sm.children.is_empty(),
            "SM must not expose its internal outline"
        );
        let layout = layout::layout_statechart(
            &parsed,
            infos[0].class_node,
            infos[0].statechart_node,
            &HashSet::new(),
            false,
            false,
        );
        for row in &layout.rows {
            let tag = parsed.nodes[row.node].tag.as_str();
            assert!(
                matches!(
                    tag,
                    "statechart"
                        | "state"
                        | "tran"
                        | "initial"
                        | "history"
                        | "choice"
                        | "else"
                        | "entry"
                        | "exit"
                        | "prologue"
                        | "action"
                        | "guard"
                ),
                "unexpected tag {} in scoped layout",
                tag
            );
            assert!(!row.key.contains("class:Beta"));
            assert!(!row.key.contains("attribute"));
        }
        assert!(
            layout
                .rows
                .iter()
                .any(|r| r.kind == qmodel_core::layout::RowKind::State)
        );
        assert!(!layout.links.is_empty());
    }

    #[test]
    fn new_template_is_valid_empty_and_accepts_first_package() {
        let text = new_model_template();
        let parsed = xml::parse(&text).expect("template parses");
        assert_eq!(xml::attr(&parsed, parsed.root, "codegen"), Some("Rust"));
        assert_eq!(language_from_doc(&parsed), "Rust");
        assert_eq!(xml::write(&parsed), text);
        assert_eq!(parsed.nodes.len(), 1);
        let problems = check::check(&text);
        assert!(
            problems.iter().all(|p| p.sev != Severity::Error),
            "template must be clean"
        );
        let edits = ops::add_package(&text, None, "SMs").expect("add package");
        let applied = ops::apply(&text, &edits).expect("apply");
        assert!(
            check::check(&applied.text)
                .iter()
                .all(|p| p.sev != Severity::Error)
        );
        let re = xml::parse(&applied.text).expect("reparse");
        assert_eq!(xml::write(&re), applied.text);
        let key = find_key_for_element(&re, "package", "SMs", None).expect("key");
        let info = hsm_selection_info(&re, &key).expect("selection info");
        assert_eq!(info.tag, "package");
        assert_eq!(info.name, "SMs");
    }

    #[test]
    fn new_umodel_template_is_valid_and_file_name_follows_kind() {
        let text = new_umodel_template();
        let parsed = umodel_core::xml::parse(&text).expect("umodel template parses");
        assert_eq!(umodel_core::xml::write(&parsed), text);
        assert!(
            umodel_core::check(&text)
                .iter()
                .all(|p| p.sev != umodel_core::xml::Severity::Error),
            "umodel template must be clean"
        );
        assert!(umodel_outline(&parsed).is_empty());
        assert_eq!(
            model_file_name("new_model", false).unwrap(),
            "new_model.qmodel"
        );
        assert_eq!(
            model_file_name("new_model", true).unwrap(),
            "new_model.umodel"
        );
        assert_eq!(
            model_file_name("new_model.qmodel", true).unwrap(),
            "new_model.umodel"
        );
        assert_eq!(
            model_file_name("dir/new_model.umodel", false).unwrap(),
            "dir/new_model.qmodel"
        );
        assert!(model_file_name("", false).is_err());
        assert!(model_file_name("a\\b", true).is_err());
    }

    #[test]
    fn model_codegen_attr_persists_language() {
        let base = new_model_template().replace(" codegen=\"Rust\"", "");
        let parsed_base = xml::parse(&base).unwrap();
        assert_eq!(xml::attr(&parsed_base, parsed_base.root, "codegen"), None);
        assert_eq!(language_from_doc(&parsed_base), "Rust");
        assert!(check::check(&base).iter().all(|p| p.sev != Severity::Error));

        let edits = ops::set_codegen_language(&base, "C").expect("set language");
        let applied = ops::apply(&base, &edits).expect("apply");
        let parsed = xml::parse(&applied.text).unwrap();
        assert_eq!(language_from_doc(&parsed), "C");
        assert_eq!(xml::write(&parsed), applied.text);
        assert!(
            check::check(&applied.text)
                .iter()
                .all(|p| p.sev != Severity::Error)
        );
        assert_eq!(xml::write(&parsed), applied.text);
        assert!(ops::set_codegen_language(&base, "TypeScript").is_err());
        let bad = applied
            .text
            .replace("codegen=\"C\"", "codegen=\"TypeScript\"");
        assert!(
            check::check(&bad)
                .iter()
                .any(|p| p.sev == Severity::Error && p.msg.contains("codegen"))
        );
    }
}

#[cfg(windows)]
fn windows_default_dir() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in ["Documents", "OneDrive\\Documents", "Desktop"] {
            let d = profile.join(sub);
            if d.is_dir() {
                return d;
            }
        }
        if profile.is_dir() {
            return profile;
        }
    }
    PathBuf::from("C:\\")
}
