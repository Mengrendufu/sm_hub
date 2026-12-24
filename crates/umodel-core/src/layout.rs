//! Linear hierarchy layout for umodel-1 views.
//! Interfaces nested in components carry a provides/requires role (shown by
//! interface shape); dependencies on other elements are stacked as explicit
//! TRANSITION-like rows under their source element.

use crate::xml::{Doc, attr, block_text};
use crate::{NAMED_TAGS, is_named, node_key, note_text};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterfaceRole {
    Provides,
    Requires,
}

impl InterfaceRole {
    pub fn label(self) -> &'static str {
        match self {
            InterfaceRole::Provides => "provides",
            InterfaceRole::Requires => "requires",
        }
    }
    pub fn from_attr(v: &str) -> Option<Self> {
        match v {
            "provides" => Some(InterfaceRole::Provides),
            "requires" => Some(InterfaceRole::Requires),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelKind {
    Dependency,
    Realize,
}

impl RelKind {
    pub fn label(self) -> &'static str {
        match self {
            RelKind::Dependency => "dependency",
            RelKind::Realize => "realize",
        }
    }
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "dependency" => Some(RelKind::Dependency),
            "realize" => Some(RelKind::Realize),
            _ => None,
        }
    }
    pub fn row_kind(self) -> RowKind {
        match self {
            RelKind::Dependency => RowKind::Dependency,
            RelKind::Realize => RowKind::Realize,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Package,
    Subsystem,
    Component,
    Interface,
    Attribute,
    Operation,
    Dependency,
    Realize,
}

impl RowKind {
    pub fn label(self) -> &'static str {
        match self {
            RowKind::Package => "package",
            RowKind::Subsystem => "subsystem",
            RowKind::Component => "component",
            RowKind::Interface => "interface",
            RowKind::Attribute => "attribute",
            RowKind::Operation => "operation",
            RowKind::Dependency => "dependency",
            RowKind::Realize => "realize",
        }
    }
    pub fn is_relation(self) -> bool {
        matches!(self, RowKind::Dependency | RowKind::Realize)
    }
    pub fn rel_kind(self) -> Option<RelKind> {
        match self {
            RowKind::Dependency => Some(RelKind::Dependency),
            RowKind::Realize => Some(RelKind::Realize),
            _ => None,
        }
    }
    pub fn is_member(self) -> bool {
        matches!(self, RowKind::Attribute | RowKind::Operation)
    }
    pub fn is_container(self) -> bool {
        matches!(
            self,
            RowKind::Package | RowKind::Subsystem | RowKind::Component
        )
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub node: usize,
    pub key: String,
    pub depth: usize,
    pub kind: RowKind,
    /// Interface role (only for RowKind::Interface).
    pub role: Option<InterfaceRole>,
    pub label: String,
    pub meta: String,
    pub doc: String,
    /// For dependency rows: resolved target element key.
    pub target: String,
    pub can_fold: bool,
    pub folded: bool,
    pub parent_row: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub source_row: usize,
    pub target_row: usize,
    pub kind: RelKind,
    pub label: String,
    pub lane: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub rows: Vec<Row>,
    pub links: Vec<Link>,
    pub lane_count: usize,
}

fn has_element_child(doc: &Doc, node: usize) -> bool {
    doc.nodes[node]
        .children
        .iter()
        .any(|&c| NAMED_TAGS.contains(&doc.nodes[c].tag.as_str()))
}

fn has_member_child(doc: &Doc, node: usize) -> bool {
    doc.nodes[node]
        .children
        .iter()
        .any(|&c| crate::is_member(&doc.nodes[c].tag))
}

struct Paths {
    by_path: HashMap<String, usize>,
    by_short: HashMap<String, Vec<String>>,
}

fn collect_named(doc: &Doc, node: usize, prefix: &mut Vec<String>, out: &mut Paths) {
    for &c in &doc.nodes[node].children {
        let tag = doc.nodes[c].tag.as_str();
        if is_named(tag) {
            let name = attr(doc, c, "name").unwrap_or("").to_string();
            if !name.is_empty() {
                prefix.push(name.clone());
                let full = prefix.join("::");
                out.by_path.insert(full.clone(), c);
                out.by_short.entry(name).or_default().push(full);
                collect_named(doc, c, prefix, out);
                prefix.pop();
                continue;
            }
        }
        collect_named(doc, c, prefix, out);
    }
}

fn resolve(refs: &Paths, value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    if v.contains("::") {
        refs.by_path.contains_key(v).then(|| v.to_string())
    } else {
        match refs.by_short.get(v) {
            Some(list) if list.len() == 1 => Some(list[0].clone()),
            _ => None,
        }
    }
}

fn element_kind(tag: &str) -> Option<RowKind> {
    match tag {
        "package" => Some(RowKind::Package),
        "subsystem" => Some(RowKind::Subsystem),
        "component" => Some(RowKind::Component),
        "interface" => Some(RowKind::Interface),
        _ => None,
    }
}

fn short_ref(key: &str) -> &str {
    key.rsplit("::").next().unwrap_or(key)
}

struct OutDep {
    node: usize,
    kind: RelKind,
    to_key: Option<String>,
}

pub fn layout(doc: &Doc, folded: &HashSet<String>) -> Layout {
    let mut refs = Paths {
        by_path: HashMap::new(),
        by_short: HashMap::new(),
    };
    collect_named(doc, doc.root, &mut Vec::new(), &mut refs);

    // Outgoing dependencies grouped by source element key, preserving XML order.
    let mut outgoing: HashMap<String, Vec<OutDep>> = HashMap::new();
    for i in 0..doc.nodes.len() {
        let n = &doc.nodes[i];
        if !crate::is_relation(&n.tag) {
            continue;
        }
        let Some(kind) = RelKind::from_tag(&n.tag) else {
            continue;
        };
        let Some(parent) = n.parent else {
            continue;
        };
        if !crate::is_named(&doc.nodes[parent].tag) {
            continue;
        }
        let from_key = node_key(doc, parent);
        let to_key = attr(doc, i, "to").and_then(|v| resolve(&refs, v));
        outgoing.entry(from_key).or_default().push(OutDep {
            node: i,
            kind,
            to_key,
        });
    }

    let mut rows: Vec<Row> = Vec::new();
    let mut row_of: HashMap<String, usize> = HashMap::new();

    fn walk(
        doc: &Doc,
        node: usize,
        depth: usize,
        parent_row: Option<usize>,
        folded: &HashSet<String>,
        outgoing: &HashMap<String, Vec<OutDep>>,
        rows: &mut Vec<Row>,
        row_of: &mut HashMap<String, usize>,
    ) {
        for &c in &doc.nodes[node].children {
            let tag = doc.nodes[c].tag.as_str();
            let Some(kind) = element_kind(tag) else {
                continue;
            };
            let key = node_key(doc, c);
            let name = attr(doc, c, "name").unwrap_or("").to_string();
            let note = note_text(doc, c);
            let role = if kind == RowKind::Interface {
                Some(
                    attr(doc, c, "role")
                        .and_then(InterfaceRole::from_attr)
                        .unwrap_or(InterfaceRole::Provides),
                )
            } else {
                None
            };
            let meta = match role {
                Some(r) => format!("interface · {}", r.label()),
                None => kind.label().to_string(),
            };
            let can_fold = has_element_child(doc, c)
                || has_member_child(doc, c)
                || outgoing.contains_key(&key);
            let is_folded = folded.contains(&key);
            let ri = rows.len();
            row_of.insert(key.clone(), ri);
            rows.push(Row {
                node: c,
                key: key.clone(),
                depth,
                kind,
                role,
                label: name,
                meta,
                doc: note,
                target: String::new(),
                can_fold,
                folded: is_folded && can_fold,
                parent_row,
            });
            if !can_fold || is_folded {
                continue;
            }
            if kind == RowKind::Interface {
                for &m in &doc.nodes[c].children {
                    let mtag = doc.nodes[m].tag.as_str();
                    let mkind = match mtag {
                        "attribute" => RowKind::Attribute,
                        "operation" => RowKind::Operation,
                        _ => continue,
                    };
                    let mkey = node_key(doc, m);
                    let mname = attr(doc, m, "name").unwrap_or("").to_string();
                    let mtype = attr(doc, m, "type").unwrap_or("").trim().to_string();
                    let meta = if mtype.is_empty() {
                        mkind.label().to_string()
                    } else {
                        mtype
                    };
                    let idx = rows.len();
                    row_of.insert(mkey.clone(), idx);
                    rows.push(Row {
                        node: m,
                        key: mkey,
                        depth: depth + 1,
                        kind: mkind,
                        role: None,
                        label: mname,
                        meta,
                        doc: note_text(doc, m),
                        target: String::new(),
                        can_fold: false,
                        folded: false,
                        parent_row: Some(ri),
                    });
                }
            }
            if let Some(deps) = outgoing.get(&key) {
                for dep in deps {
                    let dkey = node_key(doc, dep.node);
                    let label_attr = attr(doc, dep.node, "label").unwrap_or("");
                    let (target_key, meta) = match &dep.to_key {
                        Some(to_key) => {
                            let target_disp = short_ref(to_key);
                            let meta = if label_attr.is_empty() {
                                format!("→ {}", target_disp)
                            } else {
                                format!("→ {} · {}", target_disp, label_attr)
                            };
                            (to_key.clone(), meta)
                        }
                        None => {
                            let raw = attr(doc, dep.node, "to")
                                .map(str::trim)
                                .filter(|value| !value.is_empty());
                            let base = match raw {
                                Some(raw) => format!("no target (unresolved {})", raw),
                                None => "no target".to_string(),
                            };
                            let meta = if label_attr.is_empty() {
                                base
                            } else {
                                format!("{} · {}", base, label_attr)
                            };
                            (String::new(), meta)
                        }
                    };
                    let idx = rows.len();
                    row_of.insert(dkey.clone(), idx);
                    rows.push(Row {
                        node: dep.node,
                        key: dkey,
                        depth: depth + 1,
                        kind: dep.kind.row_kind(),
                        role: None,
                        label: dep.kind.label().to_string(),
                        meta,
                        doc: note_text(doc, dep.node),
                        target: target_key,
                        can_fold: false,
                        folded: false,
                        parent_row: Some(ri),
                    });
                }
            }
            walk(doc, c, depth + 1, Some(ri), folded, outgoing, rows, row_of);
        }
    }

    walk(
        doc,
        doc.root,
        0,
        None,
        folded,
        &outgoing,
        &mut rows,
        &mut row_of,
    );

    let mut lane_ranges: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut links = Vec::new();
    for (ri, row) in rows.iter().enumerate() {
        let Some(kind) = row.kind.rel_kind() else {
            continue;
        };
        if row.target.is_empty() {
            continue;
        }
        let Some(&tr) = row_of.get(&row.target) else {
            continue;
        };
        if tr == ri {
            continue;
        }
        let label = attr(doc, row.node, "label").unwrap_or("").to_string();
        let lo = ri.min(tr);
        let hi = ri.max(tr);
        let mut lane = None;
        for (li, ranges) in lane_ranges.iter().enumerate() {
            if ranges.iter().all(|&(a, b)| hi < a || lo > b) {
                lane = Some(li);
                break;
            }
        }
        let lane = match lane {
            Some(l) => l,
            None => {
                lane_ranges.push(Vec::new());
                lane_ranges.len() - 1
            }
        };
        lane_ranges[lane].push((lo, hi));
        links.push(Link {
            source_row: ri,
            target_row: tr,
            kind,
            label,
            lane,
        });
    }
    let lane_count = lane_ranges.len();

    Layout {
        rows,
        links,
        lane_count,
    }
}

pub fn find_row<'a>(layout: &'a Layout, key: &str) -> Option<&'a Row> {
    layout.rows.iter().find(|r| r.key == key)
}

#[derive(Clone, Debug)]
pub struct ElementInfo {
    pub kind: String,
    pub name: String,
    pub type_name: String,
    pub code: String,
    pub note: String,
    pub role: String,
    pub to: String,
    pub label: String,
    pub line: usize,
}

pub fn info_for_key(doc: &Doc, key: &str) -> Option<ElementInfo> {
    let node = crate::find_node_by_key(doc, key)?;
    let n = &doc.nodes[node];
    let tag = n.tag.clone();
    let name = attr(doc, node, "name").unwrap_or("").to_string();
    let note = block_text(doc, node, "note").unwrap_or_default();
    Some(ElementInfo {
        kind: tag,
        name,
        type_name: attr(doc, node, "type").unwrap_or("").to_string(),
        code: block_text(doc, node, "code").unwrap_or_default(),
        note,
        role: attr(doc, node, "role").unwrap_or("").to_string(),
        to: attr(doc, node, "to").unwrap_or("").to_string(),
        label: attr(doc, node, "label").unwrap_or("").to_string(),
        line: n.line,
    })
}
