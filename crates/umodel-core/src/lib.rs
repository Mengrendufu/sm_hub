//! umodel-1: orthogonal UML architecture model parser / checker / layout.
//! Elements: package, subsystem, component, interface, note; relations: provides, requires, realizes.

pub mod check;
pub mod layout;
pub mod ops;
pub mod xml;

pub use check::check;

use std::collections::HashMap;
use xml::{attr, Doc};

pub const NAMED_TAGS: [&str; 4] = ["package", "subsystem", "component", "interface"];
pub const ELEMENT_TAGS: [&str; 4] = ["package", "subsystem", "component", "interface"];
pub const MEMBER_TAGS: [&str; 2] = ["attribute", "operation"];
pub const DEPENDENCY_TAG: &str = "dependency";
pub const REALIZE_TAG: &str = "realize";
pub const RELATION_TAGS: [&str; 2] = ["dependency", "realize"];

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
            Some(v) if !v.is_empty() && crate::is_member(&n.tag) => format!("{}:{}", n.tag, v),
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::RowKind;
    use crate::xml::Severity;
    use std::collections::HashSet;

    const MODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">

<package name="SmHub">
    <note><![CDATA[
architecture root
    ]]></note>

    <subsystem name="Core">
        <note><![CDATA[owns the single open model]]></note>
        <component name="Workspace"/>
        <component name="Inspector"/>
        <interface name="IFlow" role="provides"/>
    </subsystem>

    <subsystem name="Views">
        <component name="HsmView"/>
    </subsystem>
</package>

<dependency from="SmHub::Views::HsmView" to="SmHub::Core::IFlow"/>
<dependency from="SmHub::Core::Workspace" to="SmHub::Core::Inspector" label="calls"/>
<dependency from="SmHub::Core::Workspace" to="SmHub::Core::IFlow"/>

</umodel>
"#;

    #[test]
    fn canonical_roundtrip() {
        let doc = xml::parse(MODEL).expect("parse");
        let out = xml::write(&doc);
        let doc2 = xml::parse(&out).expect("reparse");
        assert_eq!(xml::write(&doc2), out);
    }

    #[test]
    fn check_valid_and_layout() {
        let probs = check(MODEL);
        assert!(probs.iter().all(|p| p.sev != Severity::Error), "{:?}", probs);
        let doc = xml::parse(MODEL).expect("parse");
        let lay = layout::layout(&doc, &HashSet::new());
        assert_eq!(lay.rows.len(), 10);
        assert_eq!(lay.rows[0].key, "SmHub");
        assert_eq!(lay.rows[0].kind, RowKind::Package);
        assert_eq!(lay.rows[1].key, "SmHub::Core");
        assert_eq!(lay.rows[1].depth, 1);
        assert!(lay.rows[1].can_fold);
        let flow = lay.rows.iter().find(|r| r.kind == RowKind::Interface && r.label == "IFlow").unwrap();
        assert_eq!(flow.role, Some(crate::layout::InterfaceRole::Provides));
        assert_eq!(flow.meta, "interface · provides");
        assert!(lay.rows.iter().any(|r| r.kind == RowKind::Dependency));
        assert!(lay.rows.iter().any(|r| r.kind == RowKind::Dependency && r.meta.contains("Inspector")));
        assert_eq!(lay.links.len(), 3);
        assert!(lay.links.iter().any(|l| l.label == "calls"));
        assert!(lay.lane_count >= 1);
        let mut folded = HashSet::new();
        folded.insert("SmHub::Core".to_string());
        let lay2 = layout::layout(&doc, &folded);
        assert_eq!(lay2.rows.len(), 5);
        assert!(lay2.rows.iter().all(|r| !r.key.starts_with("SmHub::Core::")));
        assert!(lay2.links.is_empty());
    }

    #[test]
    fn attribute_operation_shape_is_freeform() {
        let loose = MODEL.replace(
            r#"<interface name="IFlow" role="provides"/>"#,
            r#"<interface name="IFlow" role="provides">
      <attribute name="buf [u8]" type="" custom="yes">
        <size expr="4"/>
      </attribute>
      <attribute name="bare"/>
      <operation name="open(path) -> bool" visibility="public">
        <param name="path" type="str"/>
        <returns type="bool"/>
      </operation>
    </interface>"#,
        );
        let probs = check(&loose);
        assert!(probs.iter().all(|p| p.sev != Severity::Error), "{:?}", probs);
        let doc = xml::parse(&loose).expect("parse loose member");
        let lay = layout::layout(&doc, &HashSet::new());
        assert!(lay.rows.iter().any(|r| {
            r.kind == RowKind::Operation && r.label == "open(path) -> bool"
        }));
        assert!(lay
            .rows
            .iter()
            .any(|r| r.kind == RowKind::Attribute && r.label == "bare"));
        let out = xml::write(&doc);
        assert!(out.contains("<size expr=\"4\"/>"), "{}", out);
        assert!(out.contains("<param name=\"path\" type=\"str\"/>"), "{}", out);
        assert!(out.contains("<attribute name=\"bare\"/>"), "{}", out);
        assert!(check(&out).iter().all(|p| p.sev != Severity::Error));
    }

    #[test]
    fn check_reports_duplicates_and_bad_refs() {
        let dup = MODEL.replace(r#"<component name="Inspector"/>"#, r#"<component name="Workspace"/>"#);
        assert!(check(&dup).iter().any(|p| p.sev == Severity::Error && p.msg.contains("duplicate sibling")));
        let bad_ref = MODEL.replace(r#"to="SmHub::Core::Inspector" label="calls"/>"#, r#"to="Nope" label="calls"/>"#);
        assert!(check(&bad_ref).iter().any(|p| p.sev == Severity::Error && p.msg.contains("unknown element")));
        let self_ref = MODEL.replace(
            r#"<dependency from="SmHub::Core::Workspace" to="SmHub::Core::IFlow"/>"#,
            r#"<dependency from="SmHub::Core::IFlow" to="SmHub::Core::IFlow"/>"#,
        );
        assert!(check(&self_ref).iter().any(|p| p.sev == Severity::Error && p.msg.contains("same element")));
        let bad_format = MODEL.replace("umodel-1", "umodel-9");
        assert!(check(&bad_format).iter().any(|p| p.sev == Severity::Error && p.msg.contains("format")));
        let bad_tag = MODEL.replace(r#"<interface name="IFlow" role="provides"/>"#, r#"<actor name="IFlow"/>"#);
        assert!(check(&bad_tag).iter().any(|p| p.sev == Severity::Error));
        let bad_role = MODEL.replace(r#"role="provides""#, r#"role="bogus""#);
        assert!(check(&bad_role).iter().any(|p| p.sev == Severity::Error && p.msg.contains("role")));
        let bad_target = MODEL.replace(
            r#"<dependency from="SmHub::Views::HsmView" to="SmHub::Core::IFlow"/>"#,
            r#"<dependency from="SmHub::Views::HsmView" to="SmHub"/>"#,
        );
        assert!(check(&bad_target).iter().any(|p| p.sev == Severity::Error && p.msg.contains("target")));
    }
}
