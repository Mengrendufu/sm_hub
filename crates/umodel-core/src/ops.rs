//! Minimal AST-based editing ops for umodel-1 (canonical re-serialization).

use crate::xml::{self, Doc, Node, Severity, attr, kids};
use crate::{
    ELEMENT_TAGS, MEMBER_TAGS, find_node_by_key, is_member, is_named, is_relation, node_key,
};
use std::collections::HashMap;

fn parse(text: &str) -> Result<Doc, String> {
    xml::parse(text).map_err(|e| e.to_string())
}

fn valid_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn set_attr(doc: &mut Doc, node: usize, key: &str, value: &str) {
    if let Some((_, v)) = doc.nodes[node].attrs.iter_mut().find(|(k, _)| k == key) {
        *v = value.to_string();
    } else {
        doc.nodes[node]
            .attrs
            .push((key.to_string(), value.to_string()));
    }
}

fn validate(text: &str) -> Result<String, String> {
    for p in crate::check(text) {
        if p.sev == Severity::Error {
            return Err(format!("line {}: {}", p.line, p.msg));
        }
    }
    Ok(text.to_string())
}

/// Resolve a reference value (short name or qualified path) against doc.
fn resolve_ref(doc: &Doc, value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    if v.contains("::") {
        return (0..doc.nodes.len())
            .find(|&i| is_named(&doc.nodes[i].tag) && node_key(doc, i) == v)
            .map(|i| node_key(doc, i));
    }
    let mut found: Option<String> = None;
    for i in 0..doc.nodes.len() {
        if is_named(&doc.nodes[i].tag) && attr(doc, i, "name") == Some(v) {
            if found.is_some() {
                return None;
            }
            found = Some(node_key(doc, i));
        }
    }
    found
}

fn short_name_counts(doc: &Doc) -> HashMap<String, usize> {
    let mut m = HashMap::new();
    for i in 0..doc.nodes.len() {
        if is_named(&doc.nodes[i].tag) {
            if let Some(n) = attr(doc, i, "name") {
                *m.entry(n.to_string()).or_insert(0) += 1;
            }
        }
    }
    m
}

fn new_qualified_path(old_key: &str, tag: &str, new_name: &str) -> String {
    let mut parts: Vec<&str> = old_key.split("::").collect();
    parts.pop();
    let last = if is_member(tag) {
        format!("{}:{}", tag, new_name)
    } else {
        new_name.to_string()
    };
    parts.push(&last);
    parts.join("::")
}

pub fn renamed_key(old_key: &str, tag: &str, new_name: &str) -> String {
    new_qualified_path(old_key, tag, new_name)
}

pub fn rename_element(text: &str, key: &str, new_name: &str) -> Result<String, String> {
    let new_name = new_name.trim();
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no element {}", key))?;
    let tag = doc.nodes[node].tag.clone();
    if !is_named(&tag) && !is_member(&tag) {
        return Err("not a renameable element".into());
    }
    // Members (attribute/operation) are documentation-only: accept any
    // non-empty name/signature text; named architecture elements stay strict.
    if is_member(&tag) {
        if new_name.is_empty() {
            return Err("name cannot be empty".into());
        }
    } else if !valid_name(new_name) {
        return Err(format!("invalid name: {}", new_name));
    }
    let old_name = attr(&doc, node, "name").unwrap_or("").to_string();
    if old_name == new_name {
        return Ok(text.to_string());
    }
    let old_doc = doc.clone();
    let new_path = new_qualified_path(key, &tag, new_name);
    let mut counts = short_name_counts(&old_doc);
    if let Some(c) = counts.get_mut(&old_name) {
        *c = c.saturating_sub(1);
    }
    *counts.entry(new_name.to_string()).or_insert(0) += 1;
    let short_unique = counts.get(new_name).copied().unwrap_or(0) == 1;

    set_attr(&mut doc, node, "name", new_name);
    for i in 0..doc.nodes.len() {
        let tag = doc.nodes[i].tag.clone();
        if !crate::is_relation(&tag) {
            continue;
        }
        for k in ["from", "to"] {
            let Some(v) = attr(&old_doc, i, k).map(String::from) else {
                continue;
            };
            if resolve_ref(&old_doc, &v).as_deref() == Some(key) {
                let replacement = if !v.contains("::") && short_unique {
                    new_name.to_string()
                } else {
                    new_path.clone()
                };
                set_attr(&mut doc, i, k, &replacement);
            }
        }
    }
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_element_kind(text: &str, key: &str, new_kind: &str) -> Result<String, String> {
    if !ELEMENT_TAGS.contains(&new_kind) {
        return Err(format!("unsupported element kind: {}", new_kind));
    }
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no element {}", key))?;
    if !is_named(&doc.nodes[node].tag) {
        return Err("not a switchable element".into());
    }
    if doc.nodes[node].tag == new_kind {
        return Ok(text.to_string());
    }
    doc.nodes[node].tag = new_kind.to_string();
    if new_kind != "interface" {
        doc.nodes[node].attrs.retain(|(k, _)| k != "role");
    }
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_element_note(text: &str, key: &str, note: &str) -> Result<String, String> {
    if note.contains("]]>") {
        return Err("\"]]>\" is not allowed in note".into());
    }
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no element {}", key))?;
    if !is_named(&doc.nodes[node].tag)
        && !is_relation(&doc.nodes[node].tag)
        && !is_member(&doc.nodes[node].tag)
    {
        return Err("not an editable element".into());
    }
    let existing = kids(&doc, node, "note").into_iter().next();
    if note.trim().is_empty() {
        if let Some(b) = existing {
            doc.nodes[node].children.retain(|&c| c != b);
        }
    } else {
        let lines: Vec<String> = note.lines().map(String::from).collect();
        if let Some(b) = existing {
            doc.nodes[b].lines = Some(lines);
            doc.nodes[b].plain_text = false;
            doc.nodes[b].self_closed = false;
        } else {
            let idx = doc.nodes.len();
            doc.nodes.push(Node {
                tag: "note".to_string(),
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
            doc.nodes[node].children.push(idx);
        }
    }
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_interface_role(text: &str, key: &str, role: &str) -> Result<String, String> {
    if !matches!(role, "provides" | "requires") {
        return Err(format!(
            "interface role must be provides/requires (got {})",
            role
        ));
    }
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no interface {}", key))?;
    if doc.nodes[node].tag != "interface" {
        return Err("not an interface".into());
    }
    set_attr(&mut doc, node, "role", role);
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_relation_label(text: &str, key: &str, label: &str) -> Result<String, String> {
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no relation {}", key))?;
    if !crate::is_relation(&doc.nodes[node].tag) {
        return Err("not a relation".into());
    }
    let trimmed = label.trim();
    if trimmed.is_empty() {
        doc.nodes[node].attrs.retain(|(k, _)| k != "label");
    } else {
        set_attr(&mut doc, node, "label", trimmed);
    }
    let out = xml::write(&doc);
    validate(&out)
}

fn push_child(
    doc: &mut Doc,
    parent: usize,
    tag: &str,
    attrs: Vec<(String, String)>,
    lines: Option<Vec<String>>,
) -> usize {
    let idx = doc.nodes.len();
    let self_closed = lines.is_none();
    let cdata_count = lines.as_ref().map(|_| 1).unwrap_or(0);
    doc.nodes.push(Node {
        tag: tag.to_string(),
        attrs,
        children: Vec::new(),
        parent: Some(parent),
        lines,
        line: 0,
        tag_end_line: 0,
        end_line: 0,
        self_closed,
        plain_text: false,
        cdata_count,
        cdata_line: 0,
        cdata_end_line: 0,
    });
    doc.nodes[parent].children.push(idx);
    idx
}

pub fn add_element(
    text: &str,
    parent_key: Option<&str>,
    tag: &str,
    name: &str,
) -> Result<String, String> {
    if !ELEMENT_TAGS.contains(&tag) {
        return Err(format!("unsupported element kind: {}", tag));
    }
    let name = name.trim();
    if !valid_name(name) {
        return Err(format!("invalid name: {}", name));
    }
    let mut doc = parse(text)?;
    let parent = match parent_key {
        Some(k) => {
            let p = find_node_by_key(&doc, k).ok_or_else(|| format!("no parent {}", k))?;
            if !is_named(&doc.nodes[p].tag) {
                return Err("parent is not a named element".into());
            }
            p
        }
        None => doc.root,
    };
    push_child(
        &mut doc,
        parent,
        tag,
        vec![("name".to_string(), name.to_string())],
        None,
    );
    let out = xml::write(&doc);
    validate(&out)
}

pub fn add_member(
    text: &str,
    interface_key: &str,
    tag: &str,
    name: &str,
    type_name: &str,
) -> Result<String, String> {
    if !MEMBER_TAGS.contains(&tag) {
        return Err(format!("unsupported member kind: {}", tag));
    }
    let name = name.trim();
    let type_name = type_name.trim();
    if name.is_empty() {
        return Err("name cannot be empty".into());
    }
    let mut doc = parse(text)?;
    let iface = find_node_by_key(&doc, interface_key)
        .ok_or_else(|| format!("no interface {}", interface_key))?;
    if doc.nodes[iface].tag != "interface" {
        return Err("members can only be added to interface".into());
    }
    let mut attrs = vec![("name".to_string(), name.to_string())];
    if !type_name.is_empty() {
        attrs.push(("type".to_string(), type_name.to_string()));
    }
    push_child(&mut doc, iface, tag, attrs, None);
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_member_type(text: &str, key: &str, type_name: &str) -> Result<String, String> {
    let type_name = type_name.trim();
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no member {}", key))?;
    if !is_member(&doc.nodes[node].tag) {
        return Err("not an attribute/operation".into());
    }
    if type_name.is_empty() {
        doc.nodes[node].attrs.retain(|(k, _)| k != "type");
    } else {
        set_attr(&mut doc, node, "type", type_name);
    }
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_operation_code(text: &str, key: &str, code: &str) -> Result<String, String> {
    if code.contains("]]>") {
        return Err("\"]]>\" is not allowed in code".into());
    }
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no operation {}", key))?;
    if doc.nodes[node].tag != "operation" {
        return Err("not an operation".into());
    }
    let existing = kids(&doc, node, "code").into_iter().next();
    if code.trim().is_empty() {
        if let Some(b) = existing {
            doc.nodes[node].children.retain(|&c| c != b);
        }
    } else {
        let lines: Vec<String> = code.lines().map(String::from).collect();
        if let Some(b) = existing {
            doc.nodes[b].lines = Some(lines);
            doc.nodes[b].plain_text = false;
            doc.nodes[b].self_closed = false;
        } else {
            push_child(&mut doc, node, "code", Vec::new(), Some(lines));
        }
    }
    let out = xml::write(&doc);
    validate(&out)
}

pub fn add_dependency(text: &str, from_key: &str, to_key: &str) -> Result<String, String> {
    let mut doc = parse(text)?;
    let from =
        find_node_by_key(&doc, from_key).ok_or_else(|| format!("no element {}", from_key))?;
    if !is_named(&doc.nodes[from].tag) {
        return Err("dependency source must be a named element".into());
    }
    let to = find_node_by_key(&doc, to_key).ok_or_else(|| format!("no element {}", to_key))?;
    let to_tag = doc.nodes[to].tag.as_str();
    if !matches!(to_tag, "component" | "interface" | "subsystem") {
        return Err("dependency target must be component/interface/subsystem".into());
    }
    if from_key == to_key {
        return Err("dependency source and target are the same".into());
    }
    let root = doc.root;
    push_child(
        &mut doc,
        root,
        "dependency",
        vec![
            ("from".to_string(), from_key.to_string()),
            ("to".to_string(), to_key.to_string()),
        ],
        None,
    );
    let out = xml::write(&doc);
    validate(&out)
}

pub fn add_realize(text: &str, from_key: &str, to_key: &str) -> Result<String, String> {
    let mut doc = parse(text)?;
    let from =
        find_node_by_key(&doc, from_key).ok_or_else(|| format!("no element {}", from_key))?;
    if !is_named(&doc.nodes[from].tag) {
        return Err("realize source must be a named element".into());
    }
    let to = find_node_by_key(&doc, to_key).ok_or_else(|| format!("no element {}", to_key))?;
    let to_tag = doc.nodes[to].tag.as_str();
    if !matches!(to_tag, "component" | "interface" | "subsystem") {
        return Err("realize target must be component/interface/subsystem".into());
    }
    if from_key == to_key {
        return Err("realize source and target are the same".into());
    }
    let root = doc.root;
    push_child(
        &mut doc,
        root,
        "realize",
        vec![
            ("from".to_string(), from_key.to_string()),
            ("to".to_string(), to_key.to_string()),
        ],
        None,
    );
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_relation_kind(text: &str, key: &str, new_kind: &str) -> Result<String, String> {
    if !crate::RELATION_TAGS.contains(&new_kind) {
        return Err(format!("unsupported relation kind: {}", new_kind));
    }
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no relation {}", key))?;
    if !is_relation(&doc.nodes[node].tag) {
        return Err("not a relation".into());
    }
    if doc.nodes[node].tag == new_kind {
        return Ok(text.to_string());
    }
    doc.nodes[node].tag = new_kind.to_string();
    let out = xml::write(&doc);
    validate(&out)
}

pub fn set_relation_target(text: &str, key: &str, new_to: &str) -> Result<String, String> {
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no relation {}", key))?;
    if !is_relation(&doc.nodes[node].tag) {
        return Err("not a relation".into());
    }
    let from_key = attr(&doc, node, "from")
        .and_then(|v| resolve_ref(&doc, v))
        .ok_or_else(|| "relation has unresolved from".to_string())?;
    let target =
        find_node_by_key(&doc, new_to).ok_or_else(|| format!("no target element {}", new_to))?;
    let target_tag = doc.nodes[target].tag.as_str();
    if !matches!(target_tag, "component" | "interface" | "subsystem") {
        return Err("relation target must be component/interface/subsystem".into());
    }
    if from_key == new_to {
        return Err("relation source and target are the same".into());
    }
    set_attr(&mut doc, node, "to", new_to);
    let out = xml::write(&doc);
    validate(&out)
}

pub fn delete_node(text: &str, key: &str) -> Result<String, String> {
    let mut doc = parse(text)?;
    let old_doc = doc.clone();
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no node {}", key))?;
    if node == doc.root {
        return Err("cannot delete root".into());
    }
    let tag = doc.nodes[node].tag.clone();
    if !matches!(
        tag.as_str(),
        "package"
            | "subsystem"
            | "component"
            | "interface"
            | "attribute"
            | "operation"
            | "dependency"
            | "realize"
    ) {
        return Err("this node cannot be deleted".into());
    }
    let mut removed_keys: Vec<String> = Vec::new();
    fn collect(doc: &Doc, n: usize, out: &mut Vec<String>) {
        out.push(node_key(doc, n));
        for &c in &doc.nodes[n].children {
            collect(doc, c, out);
        }
    }
    collect(&old_doc, node, &mut removed_keys);
    let parent = doc.nodes[node]
        .parent
        .ok_or_else(|| "no parent".to_string())?;
    doc.nodes[parent].children.retain(|&c| c != node);
    // Remove relations that reference any deleted element.
    let root = doc.root;
    let rels: Vec<usize> = doc.nodes[root]
        .children
        .iter()
        .copied()
        .filter(|&c| is_relation(&doc.nodes[c].tag))
        .collect();
    for d in rels {
        let mut hits = false;
        for k in ["from", "to"] {
            if let Some(v) = attr(&old_doc, d, k) {
                if let Some(resolved) = resolve_ref(&old_doc, v) {
                    if removed_keys.iter().any(|r| r == &resolved) {
                        hits = true;
                    }
                }
            }
        }
        if hits {
            doc.nodes[root].children.retain(|&c| c != d);
        }
    }
    let out = xml::write(&doc);
    validate(&out)
}

pub fn move_element(text: &str, key: &str, dir: i32) -> Result<String, String> {
    let mut doc = parse(text)?;
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no node {}", key))?;
    let tag = doc.nodes[node].tag.clone();
    if !is_named(&tag) && !is_member(&tag) && !is_relation(&tag) {
        return Err("this node cannot be moved".into());
    }
    if is_relation(&tag) {
        return move_dependency(text, key, dir);
    }
    let parent = doc.nodes[node]
        .parent
        .ok_or_else(|| "no parent".to_string())?;
    let sib_tag = |t: &str| {
        if is_member(&tag) {
            is_member(t)
        } else {
            is_named(t)
        }
    };
    let siblings: Vec<usize> = doc.nodes[parent]
        .children
        .iter()
        .copied()
        .filter(|&c| sib_tag(&doc.nodes[c].tag))
        .collect();
    let pos = siblings
        .iter()
        .position(|&c| c == node)
        .ok_or("node not found")?;
    let next = pos as i32 + dir;
    if next < 0 || next as usize >= siblings.len() {
        return Err("no sibling to move with".into());
    }
    let other = siblings[next as usize];
    let ia = doc.nodes[parent]
        .children
        .iter()
        .position(|&c| c == node)
        .unwrap();
    let ib = doc.nodes[parent]
        .children
        .iter()
        .position(|&c| c == other)
        .unwrap();
    doc.nodes[parent].children.swap(ia, ib);
    let out = xml::write(&doc);
    validate(&out)
}

pub fn move_dependency(text: &str, key: &str, dir: i32) -> Result<String, String> {
    let mut doc = parse(text)?;
    let old_doc = doc.clone();
    let node = find_node_by_key(&doc, key).ok_or_else(|| format!("no dependency {}", key))?;
    if !is_relation(&doc.nodes[node].tag) {
        return Err("not a relation".into());
    }
    let from_key = attr(&old_doc, node, "from")
        .and_then(|v| resolve_ref(&old_doc, v))
        .ok_or_else(|| "dependency has unresolved from".to_string())?;
    let root = doc.root;
    let siblings: Vec<usize> = doc.nodes[root]
        .children
        .iter()
        .copied()
        .filter(|&c| {
            is_relation(&doc.nodes[c].tag)
                && attr(&old_doc, c, "from")
                    .and_then(|v| resolve_ref(&old_doc, v))
                    .as_deref()
                    == Some(from_key.as_str())
        })
        .collect();
    let pos = siblings
        .iter()
        .position(|&c| c == node)
        .ok_or("dependency not found")?;
    let next = pos as i32 + dir;
    if next < 0 || next as usize >= siblings.len() {
        return Err("no sibling dependency to move with".into());
    }
    let other = siblings[next as usize];
    let ia = doc.nodes[root]
        .children
        .iter()
        .position(|&c| c == node)
        .unwrap();
    let ib = doc.nodes[root]
        .children
        .iter()
        .position(|&c| c == other)
        .unwrap();
    doc.nodes[root].children.swap(ia, ib);
    let out = xml::write(&doc);
    validate(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">

<package name="SmHub">
    <subsystem name="Core">
        <component name="Workspace"/>
        <interface name="IFlow" role="provides"/>
    </subsystem>
    <subsystem name="Views">
        <component name="HsmView"/>
    </subsystem>
</package>

<dependency from="SmHub::Views::HsmView" to="SmHub::Core::IFlow"/>
<dependency from="SmHub::Core::Workspace" to="SmHub::Core::IFlow"/>
<dependency from="SmHub::Core::Workspace" to="SmHub::Views::HsmView"/>

</umodel>
"#;

    #[test]
    fn rename_updates_relations() {
        let out = rename_element(MODEL, "SmHub::Core::Workspace", "Workbench").expect("rename");
        assert!(out.contains(r#"<component name="Workbench"/>"#), "{}", out);
        assert!(!out.contains(r#"from="SmHub::Core::Workspace""#), "{}", out);
        assert!(out.contains(r#"from="SmHub::Core::Workbench""#), "{}", out);
        assert!(crate::check(&out).iter().all(|p| p.sev != Severity::Error));
        let short = MODEL.replace(r#"to="SmHub::Core::IFlow""#, r#"to="IFlow""#);
        let out2 = rename_element(&short, "SmHub::Core::IFlow", "IContract").expect("rename short");
        assert!(out2.contains(r#"to="IContract""#), "{}", out2);
        assert!(crate::check(&out2).iter().all(|p| p.sev != Severity::Error));
    }

    #[test]
    fn kind_switch_validates_structure() {
        let out = set_element_kind(MODEL, "SmHub::Core", "component").expect("switch to component");
        assert!(out.contains(r#"<component name="Core">"#), "{}", out);
        assert!(out.contains("</component>"), "{}", out);
        assert!(crate::check(&out).iter().all(|p| p.sev != Severity::Error));
        let err = set_element_kind(MODEL, "SmHub::Core", "interface").unwrap_err();
        assert!(err.contains("interface"), "{}", err);
        let out = set_element_kind(MODEL, "SmHub::Core::IFlow", "component").expect("leaf switch");
        assert!(out.contains(r#"<component name="IFlow"/>"#), "{}", out);
    }

    #[test]
    fn note_add_update_remove() {
        let out = set_element_note(MODEL, "SmHub::Core::Workspace", "owns the single model")
            .expect("add note");
        assert!(out.contains("<note><![CDATA["), "{}", out);
        assert!(out.contains("owns the single model"), "{}", out);
        assert!(crate::check(&out).iter().all(|p| p.sev != Severity::Error));
        let out2 =
            set_element_note(&out, "SmHub::Core::Workspace", "updated note").expect("update note");
        assert!(
            out2.contains("updated note") && !out2.contains("owns the single model"),
            "{}",
            out2
        );
        let out3 = set_element_note(&out2, "SmHub::Core::Workspace", "").expect("remove note");
        assert!(!out3.contains("<note>"), "{}", out3);
        assert_eq!(xml::write(&xml::parse(&out3).unwrap()), out3);
    }

    #[test]
    fn interface_role_and_dependency_ops() {
        let out = set_interface_role(MODEL, "SmHub::Core::IFlow", "requires").expect("role");
        assert!(
            out.contains(r#"<interface name="IFlow" role="requires"/>"#),
            "{}",
            out
        );
        assert!(set_interface_role(MODEL, "SmHub::Core::IFlow", "bogus").is_err());
        let out2 = set_relation_label(MODEL, "dependency#0", "converted").expect("dep label");
        assert!(out2.contains(r#"label="converted""#), "{}", out2);
        let out3 = set_relation_label(&out2, "dependency#0", "").expect("dep label clear");
        assert!(!out3.contains("converted"), "{}", out3);
        let out4 = set_element_note(&out3, "dependency#0", "dependency note").expect("dep note");
        assert!(out4.contains("dependency note"), "{}", out4);
        let out5 = set_element_note(&out4, "dependency#0", "").expect("dep note clear");
        assert!(!out5.contains("dependency note"), "{}", out5);
        let out6 = add_realize(MODEL, "SmHub::Core::Workspace", "SmHub::Core::IFlow")
            .expect("add realize");
        assert!(
            out6.contains("<realize from=\"SmHub::Core::Workspace\""),
            "{}",
            out6
        );
        assert!(crate::check(&out6).iter().all(|p| p.sev != Severity::Error));
        let out7 = set_relation_kind(&out6, "realize#0", "dependency").expect("kind switch");
        assert!(
            out7.contains(
                "<dependency from=\"SmHub::Core::Workspace\" to=\"SmHub::Core::IFlow\"/>"
            ),
            "{}",
            out7
        );
        assert!(crate::check(&out7).iter().all(|p| p.sev != Severity::Error));
        let doc7 = xml::parse(&out7).unwrap();
        let added = (0..doc7.nodes.len())
            .rev()
            .find(|&i| doc7.nodes[i].tag == "dependency")
            .unwrap();
        let added_key = node_key(&doc7, added);
        let out8 =
            set_relation_target(&out7, &added_key, "SmHub::Views::HsmView").expect("retarget");
        assert!(
            out8.contains(
                "<dependency from=\"SmHub::Core::Workspace\" to=\"SmHub::Views::HsmView\"/>"
            ),
            "{}",
            out8
        );
        assert!(crate::check(&out8).iter().all(|p| p.sev != Severity::Error));
    }

    #[test]
    fn empty_model_add_package_interface_member_and_delete() {
        let empty = xml::write(
            &xml::parse(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\n<umodel format=\"umodel-1\"/>\n",
            )
            .unwrap(),
        );
        assert_eq!(
            empty,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\n<umodel format=\"umodel-1\"/>\n"
        );
        let out = add_element(&empty, None, "package", "Core").expect("add package");
        assert!(out.contains(r#"<package name="Core"/>"#), "{}", out);
        let out = add_element(&out, Some("Core"), "interface", "IDoc").expect("add interface");
        let out = add_member(&out, "Core::IDoc", "attribute", "path", "String").expect("add attr");
        let out = add_member(&out, "Core::IDoc", "operation", "open", "bool").expect("add op");
        assert!(
            out.contains(r#"<attribute name="path" type="String"/>"#),
            "{}",
            out
        );
        assert!(
            out.contains(r#"<operation name="open" type="bool"/>"#),
            "{}",
            out
        );
        assert!(crate::check(&out).iter().all(|p| p.sev != Severity::Error));
        let out = add_element(&out, Some("Core"), "component", "Store").expect("add component");
        let out = add_realize(&out, "Core::Store", "Core::IDoc").expect("add realize");
        let deleted = delete_node(&out, "Core::IDoc::attribute:path").expect("delete attr");
        assert!(!deleted.contains(r#"name="path""#), "{}", deleted);
        let deleted = delete_node(&deleted, "Core::IDoc").expect("delete interface");
        assert!(!deleted.contains("<realize"), "{}", deleted);
        let deleted = delete_node(&deleted, "Core").expect("delete package");
        assert_eq!(
            xml::parse(&deleted).unwrap().nodes.len(),
            1,
            "empty umodel stays valid: {}",
            deleted
        );
        assert!(
            crate::check(&deleted)
                .iter()
                .all(|p| p.sev != Severity::Error)
        );
    }

    #[test]
    fn add_member_dependency_delete_move_ops() {
        let out =
            add_member(MODEL, "SmHub::Core::IFlow", "attribute", "len", "u32").expect("add attr");
        assert!(
            out.contains(r#"<attribute name="len" type="u32"/>"#),
            "{}",
            out
        );
        let out = add_member(&out, "SmHub::Core::IFlow", "operation", "run", "").expect("add op");
        assert!(out.contains(r#"<operation name="run"/>"#), "{}", out);
        let out = set_operation_code(&out, "SmHub::Core::IFlow::operation:run", "return;")
            .expect("op code");
        assert!(out.contains("return;"), "{}", out);
        let out = set_member_type(&out, "SmHub::Core::IFlow::attribute:len", "usize")
            .expect("member type");
        assert!(out.contains(r#"type="usize""#), "{}", out);
        let out =
            set_member_type(&out, "SmHub::Core::IFlow::attribute:len", "").expect("clear type");
        assert!(out.contains(r#"<attribute name="len"/>"#), "{}", out);
        let renamed = rename_element(&out, "SmHub::Core::IFlow::attribute:len", "len [usize]")
            .expect("weird member name");
        assert!(
            renamed.contains(r#"<attribute name="len [usize]"/>"#),
            "{}",
            renamed
        );
        let out = add_member(&renamed, "SmHub::Core::IFlow", "attribute", "cap", "u32")
            .expect("add attr2");
        let moved =
            move_element(&out, "SmHub::Core::IFlow::attribute:cap", -1).expect("move member");
        let doc = xml::parse(&moved).expect("parse");
        let iface = find_node_by_key(&doc, "SmHub::Core::IFlow").unwrap();
        let names: Vec<&str> = kids(&doc, iface, "attribute")
            .iter()
            .filter_map(|&n| attr(&doc, n, "name"))
            .collect();
        assert_eq!(names, vec!["len [usize]", "cap"], "{}", moved);
        let out2 = add_dependency(&moved, "SmHub::Core::IFlow", "SmHub::Views::HsmView")
            .or_else(|_| add_dependency(&moved, "SmHub::Core::Workspace", "SmHub::Core::IFlow"))
            .expect("add dep");
        // Delete an element removes dependencies referencing it.
        let with_dep =
            add_dependency(&moved, "SmHub::Core::Workspace", "SmHub::Core::IFlow").expect("dep");
        let deleted = delete_node(&with_dep, "SmHub::Core::Workspace").expect("delete");
        assert!(!deleted.contains(r#"name="Workspace""#), "{}", deleted);
        assert!(
            crate::check(&deleted)
                .iter()
                .all(|p| p.sev != Severity::Error)
        );
        // Move dependency up/down among same source's dependencies.
        let dep2 = add_dependency(&with_dep, "SmHub::Core::Workspace", "SmHub::Views::HsmView")
            .expect("dep2");
        let moved_dep = move_dependency(&dep2, "dependency#2", -1).expect("move dep");
        assert!(
            crate::check(&moved_dep)
                .iter()
                .all(|p| p.sev != Severity::Error)
        );
        let _ = out2;
    }
}
