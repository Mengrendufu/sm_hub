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
        "dependency" | "realize" => &["from", "to", "label"],
        "note" => &[],
        _ => &[],
    }
}

fn allowed_child(parent: &str, child: &str) -> bool {
    match parent {
        "umodel" => ELEMENT_TAGS.contains(&child) || RELATION_TAGS.contains(&child),
        "package" => matches!(
            child,
            "package" | "subsystem" | "component" | "interface" | "note"
        ),
        "subsystem" => matches!(child, "subsystem" | "component" | "interface" | "note"),
        "component" => matches!(child, "component" | "interface" | "note"),
        "interface" => matches!(child, "note" | "attribute" | "operation"),
        "attribute" => child == "note",
        "operation" => matches!(child, "note" | "code"),
        "dependency" => child == "note",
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
                for req in ["from", "to"] {
                    match attr(doc, node, req) {
                        None => probs.push(Problem {
                            sev: Severity::Error,
                            line: n.line,
                            msg: format!("<{}> requires {}", tag, req),
                        }),
                        Some(v) if v.trim().is_empty() => probs.push(Problem {
                            sev: Severity::Error,
                            line: n.line,
                            msg: format!("<{}> has empty {}", tag, req),
                        }),
                        _ => {}
                    }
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
            let from = attr(&doc, i, "from");
            let to = attr(&doc, i, "to");
            let mut resolved_from: Option<String> = None;
            let mut resolved_to: Option<String> = None;
            if let Some(f) = from {
                match resolve_ref(&refs, f) {
                    Ok(p) => resolved_from = Some(p),
                    Err(e) => probs.push(Problem {
                        sev: Severity::Error,
                        line: n.line,
                        msg: format!("{} from: {}", n.tag, e),
                    }),
                }
            }
            if let Some(t) = to {
                match resolve_ref(&refs, t) {
                    Ok(p) => {
                        resolved_to = Some(p.clone());
                        if let Some(&target_node) = refs.by_path.get(&p) {
                            let target_tag = doc.nodes[target_node].tag.as_str();
                            if !matches!(target_tag, "component" | "interface" | "subsystem") {
                                probs.push(Problem {
                                    sev: Severity::Error,
                                    line: n.line,
                                    msg: format!(
                                        "{} target must be component/interface/subsystem (got {})",
                                        n.tag, target_tag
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
