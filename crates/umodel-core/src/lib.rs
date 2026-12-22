//! Pure umodel-1 parser, structural checker, canonical writer, and layout.

pub mod check;
pub mod layout;
pub mod xml;

pub use check::check;

use std::collections::HashMap;
use xml::{Doc, attr};

pub const ELEMENT_TAGS: [&str; 4] = ["package", "subsystem", "component", "interface"];
pub const MEMBER_TAGS: [&str; 2] = ["attribute", "operation"];
pub const NAMED_TAGS: [&str; 4] = ["package", "subsystem", "component", "interface"];
pub const RELATION_TAGS: [&str; 2] = ["dependency", "realize"];
pub const DEPENDENCY_TAG: &str = "dependency";
pub const REALIZE_TAG: &str = "realize";

pub fn is_named(tag: &str) -> bool {
    NAMED_TAGS.contains(&tag)
}

pub fn is_relation(tag: &str) -> bool {
    RELATION_TAGS.contains(&tag)
}

pub fn is_member(tag: &str) -> bool {
    MEMBER_TAGS.contains(&tag)
}

fn ord_among_siblings(doc: &Doc, node: usize) -> usize {
    let Some(parent) = doc.nodes[node].parent else {
        return 0;
    };
    let tag = &doc.nodes[node].tag;
    doc.nodes[parent]
        .children
        .iter()
        .take_while(|&&c| c != node)
        .filter(|&&c| &doc.nodes[c].tag == tag)
        .count()
}

/// Stable key for an element/note node: qualified name path ("Pkg::Sub::Comp")
/// for named elements; "note#N" for notes.
pub fn node_key(doc: &Doc, node: usize) -> String {
    let mut segs: Vec<String> = Vec::new();
    let mut cur = Some(node);
    while let Some(i) = cur {
        let n = &doc.nodes[i];
        if n.tag == "umodel" {
            break;
        }
        let seg = match attr(doc, i, "name") {
            Some(v) if !v.is_empty() && is_member(&n.tag) => format!("{}:{}", n.tag, v),
            Some(v) if !v.is_empty() => v.to_string(),
            _ => format!("{}#{}", n.tag, ord_among_siblings(doc, i)),
        };
        segs.push(seg);
        cur = n.parent;
    }
    segs.reverse();
    segs.join("::")
}

pub fn key_map(doc: &Doc) -> HashMap<usize, String> {
    (0..doc.nodes.len())
        .map(|i| (i, node_key(doc, i)))
        .collect()
}

pub fn find_node_by_key(doc: &Doc, key: &str) -> Option<usize> {
    (0..doc.nodes.len()).find(|&i| node_key(doc, i) == key)
}

pub fn note_text(doc: &Doc, node: usize) -> String {
    xml::block_text(doc, node, "note").unwrap_or_default()
}
