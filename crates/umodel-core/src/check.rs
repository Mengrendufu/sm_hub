//! Structural / reference checks for umodel-1.

use crate::xml::{self, Doc, Problem, Severity, attr, block_text};
use crate::{ELEMENT_TAGS, MEMBER_TAGS, NAMED_TAGS, RELATION_TAGS};
use std::collections::HashMap;

fn is_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn allowed_attrs(tag: &str) -> &'static [&'static str] {
    match tag {
        "umodel" => &["format"],
        "package" | "subsystem" | "component" => &["name"],
        "interface" => &["name", "role"],
        "attribute" | "operation" => &["name", "type"],
        "dependency" | "realize" => &["to", "label"],
        "note" => &[],
        _ => &[],
    }
}

fn relation_owner_allowed(relation: &str, owner: &str) -> bool {
    match relation {
        "dependency" => matches!(owner, "package" | "subsystem" | "component" | "interface"),
        "realize" => matches!(owner, "subsystem" | "component"),
        _ => false,
    }
}

fn relation_target_allowed(relation: &str, target: &str) -> bool {
    match relation {
        "dependency" => matches!(target, "component" | "interface" | "subsystem"),
        "realize" => target == "interface",
        _ => false,
    }
}

fn allowed_child(parent: &str, child: &str) -> bool {
    match parent {
        "umodel" => ELEMENT_TAGS.contains(&child),
        "package" => {
            matches!(
                child,
                "package" | "subsystem" | "component" | "interface" | "note"
            ) || relation_owner_allowed(child, parent)
        }
        "subsystem" => {
            matches!(child, "subsystem" | "component" | "interface" | "note")
                || relation_owner_allowed(child, parent)
        }
        "component" => {
            matches!(child, "component" | "interface" | "note")
                || relation_owner_allowed(child, parent)
        }
        "interface" => {
            matches!(child, "note" | "attribute" | "operation")
                || relation_owner_allowed(child, parent)
        }
        "attribute" => child == "note",
        "operation" => matches!(child, "note" | "code"),
        "dependency" | "realize" => child == "note",
        _ => false,
    }
}

struct NamedRefs {
    by_path: HashMap<String, usize>,
    by_short: HashMap<String, Vec<String>>,
}

fn collect_named(doc: &Doc, node: usize, path: &mut Vec<String>, out: &mut NamedRefs) {
    for &c in &doc.nodes[node].children {
        let tag = doc.nodes[c].tag.as_str();
        if NAMED_TAGS.contains(&tag) {
            let name = attr(doc, c, "name").unwrap_or("").to_string();
            if !name.is_empty() {
                path.push(name.clone());
                let full = path.join("::");
                out.by_path.insert(full.clone(), c);
                out.by_short.entry(name).or_default().push(full);
                collect_named(doc, c, path, out);
                path.pop();
                continue;
            }
        }
        collect_named(doc, c, path, out);
    }
}

fn resolve_ref(refs: &NamedRefs, value: &str) -> Result<String, String> {
    let v = value.trim();
    if v.is_empty() {
        return Err("empty reference".into());
    }
    if v.contains("::") {
        if refs.by_path.contains_key(v) {
            Ok(v.to_string())
        } else {
            Err(format!("unknown element {}", v))
        }
    } else {
        match refs.by_short.get(v) {
            Some(list) if list.len() == 1 => Ok(list[0].clone()),
            Some(_) => Err(format!("ambiguous element {} (use qualified Pkg::Name)", v)),
            None => Err(format!("unknown element {}", v)),
        }
    }
}

pub fn check(text: &str) -> Vec<Problem> {
    let doc = match xml::parse(text) {
        Ok(d) => d,
        Err(e) => {
            return vec![Problem {
                sev: Severity::Error,
                line: e.line,
                msg: e.msg,
            }];
        }
    };
    let mut probs = doc.problems.clone();
    let root = doc.root;
    if doc.nodes[root].tag != "umodel" {
        probs.push(Problem {
            sev: Severity::Error,
            line: doc.nodes[root].line,
            msg: "root element must be <umodel>".into(),
        });
    }
    if attr(&doc, root, "format") != Some(xml::FORMAT) {
        probs.push(Problem {
            sev: Severity::Error,
            line: doc.nodes[root].line,
            msg: format!("format must be \"{}\"", xml::FORMAT),
        });
    }

    // Validate attrs / child tags / names / duplicate siblings.
    fn walk(doc: &Doc, node: usize, freeform: bool, probs: &mut Vec<Problem>) {
        let n = &doc.nodes[node];
        let tag = n.tag.as_str();
        // Attribute/operation are documentation-only members (not codegen):
        // their shape and everything nested inside them is free-form.
        let inside_member = freeform || MEMBER_TAGS.contains(&tag);
        if !inside_member {
            let allowed = allowed_attrs(tag);
            for (k, _) in &n.attrs {
                if !allowed.contains(&k.as_str()) {
                    probs.push(Problem {
                        sev: Severity::Error,
                        line: n.line,
                        msg: format!("unknown attribute {} on <{}>", k, tag),
                    });
                }
            }
            if tag == "umodel" && attr(doc, node, "format").is_none() {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: n.line,
                    msg: "missing format attribute".into(),
                });
            }
            if NAMED_TAGS.contains(&tag) {
                match attr(doc, node, "name") {
                    None => probs.push(Problem {
                        sev: Severity::Error,
                        line: n.line,
                        msg: format!("<{}> requires name", tag),
                    }),
                    Some(v) if !is_name(v) => probs.push(Problem {
                        sev: Severity::Error,
                        line: n.line,
                        msg: format!("invalid name \"{}\"", v),
                    }),
                    _ => {}
                }
            }
            if tag == "interface" {
                if let Some(role) = attr(doc, node, "role") {
                    if !matches!(role, "provides" | "requires") {
                        probs.push(Problem {
                            sev: Severity::Error,
                            line: n.line,
                            msg: format!(
                                "interface role must be \"provides\" or \"requires\" (got \"{}\")",
                                role
                            ),
                        });
                    }
                }
            }
            if RELATION_TAGS.contains(&tag) {
                match attr(doc, node, "to") {
                    None => {}
                    Some(v) if v.trim().is_empty() => probs.push(Problem {
                        sev: Severity::Error,
                        line: n.line,
                        msg: format!("<{}> has empty to", tag),
                    }),
                    _ => {}
                }
            }
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        for &c in &n.children {
            let child = &doc.nodes[c];
            if !inside_member && !allowed_child(tag, &child.tag) {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: child.line,
                    msg: format!("<{}> is not allowed inside <{}>", child.tag, tag),
                });
            }
            let child_is_member = MEMBER_TAGS.contains(&child.tag.as_str());
            if !inside_member && (NAMED_TAGS.contains(&child.tag.as_str()) || child_is_member) {
                if let Some(name) = attr(doc, c, "name") {
                    if let Some(prev) = seen.insert(name.to_string(), child.line) {
                        probs.push(Problem {
                            sev: if child_is_member {
                                Severity::Warning
                            } else {
                                Severity::Error
                            },
                            line: child.line,
                            msg: format!(
                                "duplicate sibling name \"{}\" (first at line {})",
                                name, prev
                            ),
                        });
                    }
                }
            }
            walk(doc, c, inside_member, probs);
        }
        if (tag == "note" || tag == "code") && n.plain_text {
            probs.push(Problem {
                sev: Severity::Warning,
                line: n.line,
                msg: format!("{} text should be inside <![CDATA[...]]>", tag),
            });
        }
        let _ = block_text(doc, node, "note");
    }
    walk(&doc, root, false, &mut probs);

    // References.
    let mut refs = NamedRefs {
        by_path: HashMap::new(),
        by_short: HashMap::new(),
    };
    collect_named(&doc, root, &mut Vec::new(), &mut refs);
    for i in 0..doc.nodes.len() {
        let n = &doc.nodes[i];
        if RELATION_TAGS.contains(&n.tag.as_str()) {
            let owner_allowed = n.parent.is_some_and(|parent| {
                relation_owner_allowed(&n.tag, &doc.nodes[parent].tag)
            });
            let resolved_from = if owner_allowed {
                n.parent.map(|parent| crate::node_key(&doc, parent))
            } else {
                None
            };
            if !owner_allowed {
                let expected = if n.tag == "realize" {
                    "a subsystem/component"
                } else {
                    "a package/subsystem/component/interface"
                };
                probs.push(Problem {
                    sev: Severity::Error,
                    line: n.line,
                    msg: format!("<{}> must be owned by {}", n.tag, expected),
                });
            }
            let to = attr(&doc, i, "to");
            let mut resolved_to: Option<String> = None;
            if let Some(t) = to {
                match resolve_ref(&refs, t) {
                    Ok(p) => {
                        resolved_to = Some(p.clone());
                        if let Some(&target_node) = refs.by_path.get(&p) {
                            let target_tag = doc.nodes[target_node].tag.as_str();
                            if !relation_target_allowed(&n.tag, target_tag) {
                                let expected = if n.tag == "realize" {
                                    "interface"
                                } else {
                                    "component/interface/subsystem"
                                };
                                probs.push(Problem {
                                    sev: Severity::Error,
                                    line: n.line,
                                    msg: format!(
                                        "{} target must be {} (got {})",
                                        n.tag, expected, target_tag
                                    ),
                                });
                            }
                        }
                    }
                    Err(e) => probs.push(Problem {
                        sev: Severity::Error,
                        line: n.line,
                        msg: format!("{} to: {}", n.tag, e),
                    }),
                }
            }
            if resolved_from.is_some() && resolved_from == resolved_to {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: n.line,
                    msg: format!("<{}> source and target are the same element", n.tag),
                });
            }
        }
    }
    probs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn errors(text: &str) -> Vec<String> {
        check(text)
            .into_iter()
            .filter(|problem| problem.sev == Severity::Error)
            .map(|problem| problem.msg)
            .collect()
    }

    fn model(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<umodel format=\"umodel-1\">\n{body}\n</umodel>\n"
        )
    }

    #[test]
    fn relation_ownership_depends_on_relation_kind() {
        let legal = model(
            r#"    <package name="P">
        <component name="C">
            <dependency to="P::I" label="uses"/>
            <realize to="P::I" label="implements"/>
            <realize label="unbound"/>
        </component>
        <subsystem name="S">
            <dependency to="P::C" label="uses"/>
            <realize to="P::I" label="implements"/>
        </subsystem>
        <interface name="I" role="provides">
            <dependency to="P::C" label="uses"/>
        </interface>
    </package>"#,
        );
        assert!(errors(&legal).is_empty(), "{:?}", errors(&legal));

        for (owner, relation) in [
            ("package", "<package name=\"P\">\n    <interface name=\"I\" role=\"provides\"/>\n    <realize to=\"P::I\"/>\n</package>"),
            ("interface", "<package name=\"P\">\n    <interface name=\"I\" role=\"provides\">\n        <realize to=\"P::I\"/>\n    </interface>\n</package>"),
        ] {
            let errs = errors(&model(relation));
            assert!(
                errs.iter()
                    .any(|msg| msg.contains(&format!("<realize> is not allowed inside <{owner}>"))),
                "{owner}: {errs:?}"
            );
            assert!(
                errs.iter()
                    .any(|msg| msg.contains("<realize> must be owned by a subsystem/component")),
                "{owner}: {errs:?}"
            );
        }
    }

    #[test]
    fn relation_target_kind_depends_on_relation_kind() {
        let bad_realize = model(
            r#"    <package name="P">
        <component name="C">
            <realize to="P::S" label="implements"/>
        </component>
        <subsystem name="S"/>
    </package>"#,
        );
        let errs = errors(&bad_realize);
        assert!(
            errs.iter()
                .any(|msg| msg.contains("realize target must be interface (got subsystem)")),
            "{errs:?}"
        );

        let legal_dependency = model(
            r#"    <package name="P">
        <component name="C">
            <dependency to="P::S" label="uses"/>
        </component>
        <subsystem name="S"/>
    </package>"#,
        );
        assert!(
            errors(&legal_dependency).is_empty(),
            "{:?}",
            errors(&legal_dependency)
        );

        let bad_dependency = model(
            r#"    <package name="P">
        <component name="C">
            <dependency to="P::Sub" label="uses"/>
        </component>
        <package name="Sub"/>
    </package>"#,
        );
        let errs = errors(&bad_dependency);
        assert!(
            errs.iter()
                .any(|msg| msg.contains("dependency target must be component/interface/subsystem (got package)")),
            "{errs:?}"
        );
    }

    #[test]
    fn unbound_relations_are_valid_but_empty_target_is_invalid() {
        let unbound = model(
            r#"    <package name="P">
        <component name="C">
            <dependency label="uses"/>
            <realize label="implements"/>
        </component>
    </package>"#,
        );
        assert!(errors(&unbound).is_empty(), "{:?}", errors(&unbound));

        let empty = model(
            r#"    <package name="P">
        <component name="C">
            <dependency to="" label="uses"/>
            <realize to="" label="implements"/>
        </component>
    </package>"#,
        );
        let errs = errors(&empty);
        assert!(errs.iter().any(|msg| msg.contains("<dependency> has empty to")), "{errs:?}");
        assert!(errs.iter().any(|msg| msg.contains("<realize> has empty to")), "{errs:?}");
    }
}
