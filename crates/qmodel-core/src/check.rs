//! Semantic checker for qmodel-1. Port of check() in js/qmodel-xml.js.

use crate::xml::*;
use std::collections::{HashMap, HashSet};

fn is_signal_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn check(text: &str) -> Vec<Problem> {
    let doc = match parse(text) {
        Ok(d) => d,
        Err(e) => {
            return vec![Problem {
                sev: Severity::Error,
                line: e.line,
                msg: e.msg,
            }];
        }
    };
    let mut probs: Vec<Problem> = doc.problems.clone();
    let root = doc.root;

    // --- structure ---
    if doc.nodes[root].tag != "model" {
        probs.push(Problem {
            sev: Severity::Error,
            line: doc.nodes[root].line,
            msg: "root element must be <model>".into(),
        });
    }
    if attr(&doc, root, "format") != Some(FORMAT) {
        probs.push(Problem {
            sev: Severity::Error,
            line: doc.nodes[root].line,
            msg: format!("format must be \"{}\"", FORMAT),
        });
    }
    if !matches!(attr(&doc, root, "framework"), Some("qpc") | Some("qpcpp")) {
        probs.push(Problem {
            sev: Severity::Error,
            line: doc.nodes[root].line,
            msg: "framework must be \"qpc\" or \"qpcpp\"".into(),
        });
    }
    if let Some(lang) = attr(&doc, root, "codegen") {
        if !matches!(lang, "C" | "Rust") {
            probs.push(Problem {
                sev: Severity::Error,
                line: doc.nodes[root].line,
                msg: "codegen must be \"C\" or \"Rust\"".into(),
            });
        }
    }

    fn walk(doc: &Doc, idx: usize, parent: Option<usize>, probs: &mut Vec<Problem>) {
        let n = &doc.nodes[idx];
        let ln = n.line;
        if let Some(pi) = parent {
            let p = &doc.nodes[pi];
            if rank(&p.tag, &n.tag) < 0 {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: ln,
                    msg: format!("<{}> is not allowed in <{}>", n.tag, p.tag),
                });
            }
        }
        let ao = attr_order(&n.tag);
        for (k, _) in &n.attrs {
            if !ao.contains(&k.as_str()) {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: ln,
                    msg: format!("unknown attribute {} on <{}>", k, n.tag),
                });
            }
        }
        if is_block(&n.tag) {
            if n.lines
                .as_ref()
                .map(|ls| ls.iter().any(|l| l.contains("]]>")))
                .unwrap_or(false)
            {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: ln,
                    msg: "block content contains \"]]>\"; break it up, e.g. \"] ]>\"".into(),
                });
            }
            if n.plain_text {
                probs.push(Problem {
                    sev: Severity::Warning,
                    line: ln,
                    msg: "block content is not in a CDATA section".into(),
                });
            }
            if n.cdata_count > 1 {
                probs.push(Problem {
                    sev: Severity::Warning,
                    line: ln,
                    msg: "block has more than one CDATA section".into(),
                });
            }
        }
        let ch = &n.children;
        let first_else = ch.iter().position(|&c| doc.nodes[c].tag == "else");
        if let Some(fe) = first_else {
            if fe != ch.len() - 1 {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[ch[fe]].line,
                    msg: "<else> must be last".into(),
                });
            }
        }
        let elses = kids(doc, idx, "else");
        if elses.len() > 1 {
            probs.push(Problem {
                sev: Severity::Error,
                line: doc.nodes[elses[1]].line,
                msg: "more than one <else>".into(),
            });
        }
        if n.tag == "choice" && kids(doc, idx, "guard").len() != 1 {
            probs.push(Problem {
                sev: Severity::Error,
                line: ln,
                msg: "<choice> needs exactly one <guard>".into(),
            });
        }
        for &c in ch {
            walk(doc, c, Some(idx), probs);
        }
    }
    walk(&doc, root, None, &mut probs);

    // --- names and references, per class ---
    let mut classes: Vec<usize> = Vec::new();
    fn pkg_walk(doc: &Doc, p: usize, classes: &mut Vec<usize>, probs: &mut Vec<Problem>) {
        let pkgs = kids(doc, p, "package");
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for &x in &pkgs {
            if let Some(name) = attr(doc, x, "name") {
                if seen.insert(name, x).is_some() {
                    probs.push(Problem {
                        sev: Severity::Error,
                        line: doc.nodes[x].line,
                        msg: format!("duplicate package \"{}\"", name),
                    });
                }
            }
        }
        for &c in &doc.nodes[p].children {
            if doc.nodes[c].tag == "class" {
                classes.push(c);
            } else if doc.nodes[c].tag == "package" {
                pkg_walk(doc, c, classes, probs);
            }
        }
    }
    pkg_walk(&doc, root, &mut classes, &mut probs);

    let mut seen_classes: HashMap<&str, usize> = HashMap::new();
    for &c in &classes {
        if let Some(name) = attr(&doc, c, "name") {
            if seen_classes.insert(name, c).is_some() {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[c].line,
                    msg: format!("duplicate class \"{}\"", name),
                });
            }
        }
    }

    for &cls in &classes {
        // members: C struct fields / Rust struct fields and C functions / Rust
        // inherent methods occupy separate namespaces, so an attribute and an
        // operation may share a name; duplicates remain invalid within each kind.
        for tag in ["attribute", "operation"] {
            let mut seen_m: HashMap<&str, usize> = HashMap::new();
            for &m in &doc.nodes[cls].children {
                if doc.nodes[m].tag != tag {
                    continue;
                }
                if let Some(name) = attr(&doc, m, "name") {
                    if seen_m.insert(name, m).is_some() {
                        probs.push(Problem {
                            sev: Severity::Error,
                            line: doc.nodes[m].line,
                            msg: format!("duplicate {} \"{}\"", tag, name),
                        });
                    }
                }
            }
        }
        let machines = kids(&doc, cls, "statechart");
        let mut all_states: Vec<usize> = Vec::new();
        for &m in &machines {
            all_states.extend(kids(&doc, m, "state"));
        }
        let mut by_name: HashMap<&str, usize> = HashMap::new();
        for &s in &all_states {
            if let Some(name) = attr(&doc, s, "name") {
                if by_name.insert(name, s).is_some() {
                    probs.push(Problem {
                        sev: Severity::Error,
                        line: doc.nodes[s].line,
                        msg: format!("duplicate state \"{}\"", name),
                    });
                }
            }
        }
        for &m in &machines {
            check_machine(&doc, m, &by_name, &mut probs);
        }
    }

    // --- canonical form ---
    if !probs.iter().any(|p| p.sev == Severity::Error) {
        let canon = write(&doc);
        let canon_lines: Vec<&str> = canon.split('\n').collect();
        let have_lines: Vec<&str> = doc.text.split('\n').collect();
        let n = canon_lines.len().max(have_lines.len());
        for i in 0..n {
            if canon_lines.get(i) != have_lines.get(i) {
                let expected = match canon_lines.get(i) {
                    Some(s) => format!("{:?}", s),
                    None => "\"(end of file)\"".to_string(),
                };
                probs.push(Problem {
                    sev: Severity::Warning,
                    line: i + 1,
                    msg: format!("not in canonical form here; expected: {}", expected),
                });
                break;
            }
        }
    }

    probs.sort_by_key(|p| p.line);
    probs
}

fn check_machine(doc: &Doc, m: usize, by_name: &HashMap<&str, usize>, probs: &mut Vec<Problem>) {
    let states = kids(doc, m, "state");
    let mut local: HashMap<&str, usize> = HashMap::new();
    for &s in &states {
        if let Some(name) = attr(doc, s, "name") {
            local.insert(name, s);
        }
    }
    let sup =
        |s: usize| -> Option<usize> { attr(doc, s, "super").and_then(|p| local.get(p).copied()) };
    let sup_name = |s: usize| -> Option<&str> { attr(doc, s, "super") };
    let children = |s: usize| -> Vec<usize> {
        states
            .iter()
            .copied()
            .filter(|&c| {
                attr(doc, c, "super").is_some() && attr(doc, c, "super") == attr(doc, s, "name")
            })
            .collect()
    };
    let is_ancestor = |a: usize, s: usize| -> bool {
        let mut x = sup(s);
        let mut n = 0;
        while let Some(p) = x {
            if p == a {
                return true;
            }
            n += 1;
            if n > 1000 {
                break;
            }
            x = sup(p);
        }
        false
    };

    // hierarchy
    for &s in &states {
        let Some(pname) = sup_name(s) else { continue };
        if !local.contains_key(pname) {
            let in_other = by_name.contains_key(pname);
            probs.push(Problem {
                sev: Severity::Error,
                line: doc.nodes[s].line,
                msg: if in_other {
                    format!("super \"{}\" is in another state machine", pname)
                } else {
                    format!("unknown super state \"{}\"", pname)
                },
            });
            continue;
        }
        let mut seen: HashSet<usize> = HashSet::new();
        seen.insert(s);
        let mut a = sup(s);
        while let Some(x) = a {
            if !seen.insert(x) {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[s].line,
                    msg: format!(
                        "super-state cycle through \"{}\"",
                        attr(doc, s, "name").unwrap_or("?")
                    ),
                });
                break;
            }
            a = sup(x);
        }
    }

    // targets / branches
    let mut targeted: HashSet<usize> = HashSet::new();
    fn check_target(
        doc: &Doc,
        n: usize,
        owner: Option<usize>,
        local: &HashMap<&str, usize>,
        by_name: &HashMap<&str, usize>,
        probs: &mut Vec<Problem>,
        targeted: &mut HashSet<usize>,
        is_ancestor: &dyn Fn(usize, usize) -> bool,
    ) {
        let via = attr(doc, n, "via");
        if let Some(v) = via {
            if v != "history" {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[n].line,
                    msg: "via must be \"history\"".into(),
                });
            }
        }
        let t = attr(doc, n, "target");
        if via.is_some() && t.is_none() {
            probs.push(Problem {
                sev: Severity::Error,
                line: doc.nodes[n].line,
                msg: format!("via=\"{}\" without a target", via.unwrap_or("")),
            });
        }
        let Some(t) = t else { return };
        let Some(&ts) = local.get(t) else {
            let in_other = by_name.contains_key(t);
            probs.push(Problem {
                sev: Severity::Error,
                line: doc.nodes[n].line,
                msg: if in_other {
                    format!("target \"{}\" is in another state machine", t)
                } else {
                    format!("unknown target state \"{}\"", t)
                },
            });
            return;
        };
        targeted.insert(ts);
        if via == Some("history") && kids(doc, ts, "history").is_empty() {
            probs.push(Problem {
                sev: Severity::Error,
                line: doc.nodes[n].line,
                msg: format!("target \"{}\" has no <history>", t),
            });
        }
        if let Some(o) = owner {
            if doc.nodes[n].tag == "initial" && !is_ancestor(o, ts) {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[n].line,
                    msg: format!(
                        "initial target \"{}\" is not a substate of \"{}\"",
                        t,
                        attr(doc, o, "name").unwrap_or("?")
                    ),
                });
            }
            if doc.nodes[n].tag == "history" && !is_ancestor(o, ts) {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[n].line,
                    msg: format!(
                        "history target \"{}\" is not a substate of \"{}\"",
                        t,
                        attr(doc, o, "name").unwrap_or("?")
                    ),
                });
            }
        }
    }
    fn branches(
        doc: &Doc,
        n: usize,
        local: &HashMap<&str, usize>,
        by_name: &HashMap<&str, usize>,
        probs: &mut Vec<Problem>,
        targeted: &mut HashSet<usize>,
        is_ancestor: &dyn Fn(usize, usize) -> bool,
    ) {
        for &b in &doc.nodes[n].children {
            let bt = doc.nodes[b].tag.as_str();
            if bt != "choice" && bt != "else" {
                continue;
            }
            let nested = doc.nodes[b]
                .children
                .iter()
                .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
            if nested && attr(doc, b, "target").is_some() {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[b].line,
                    msg: "a branch leads either to a target or to a nested choice, not both".into(),
                });
            }
            check_target(doc, b, None, local, by_name, probs, targeted, is_ancestor);
            branches(doc, b, local, by_name, probs, targeted, is_ancestor);
        }
    }

    for i in kids(doc, m, "initial") {
        check_target(
            doc,
            i,
            None,
            &local,
            by_name,
            probs,
            &mut targeted,
            &is_ancestor,
        );
    }
    if kids(doc, m, "initial").len() != 1 {
        probs.push(Problem {
            sev: Severity::Error,
            line: doc.nodes[m].line,
            msg: format!("<{}> needs exactly one <initial>", doc.nodes[m].tag),
        });
    }

    for &s in &states {
        let inits = kids(doc, s, "initial");
        for i in inits {
            check_target(
                doc,
                i,
                Some(s),
                &local,
                by_name,
                probs,
                &mut targeted,
                &is_ancestor,
            );
        }
        let hists = kids(doc, s, "history");
        for h in hists {
            if children(s).is_empty() {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[h].line,
                    msg: "history in a leaf state".into(),
                });
            }
            check_target(
                doc,
                h,
                Some(s),
                &local,
                by_name,
                probs,
                &mut targeted,
                &is_ancestor,
            );
        }
        let mut trigs: HashMap<String, usize> = HashMap::new();
        for t in kids(doc, s, "tran") {
            let has_branches = doc.nodes[t]
                .children
                .iter()
                .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
            if has_branches && attr(doc, t, "target").is_some() {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[t].line,
                    msg: "a transition with choices has no target of its own".into(),
                });
            }
            if has_branches && kids(doc, t, "choice").is_empty() {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[t].line,
                    msg: "<else> without <choice>".into(),
                });
            }
            check_target(
                doc,
                t,
                None,
                &local,
                by_name,
                probs,
                &mut targeted,
                &is_ancestor,
            );
            branches(doc, t, &local, by_name, probs, &mut targeted, &is_ancestor);
            let list = trig_list(attr(doc, t, "trig").unwrap_or(""));
            for sig in &list {
                if !is_signal_name(sig) {
                    probs.push(Problem {
                        sev: Severity::Error,
                        line: doc.nodes[t].line,
                        msg: format!("not a signal name: \"{}\"", sig),
                    });
                } else if trigs.contains_key(*sig) {
                    probs.push(Problem {
                        sev: Severity::Error,
                        line: doc.nodes[t].line,
                        msg: format!("trigger {} appears more than once in \"{}\" (use choices in one transition)", sig, attr(doc, s, "name").unwrap_or("?")),
                    });
                }
                trigs.insert(sig.to_string(), t);
            }
            if list.contains(&CATCH_ALL) && list.len() > 1 {
                probs.push(Problem {
                    sev: Severity::Error,
                    line: doc.nodes[t].line,
                    msg: format!("{} cannot be combined with other triggers", CATCH_ALL),
                });
            }
            let mut uniq: HashSet<&str> = HashSet::new();
            for sig in &list {
                if !uniq.insert(sig) {
                    probs.push(Problem {
                        sev: Severity::Error,
                        line: doc.nodes[t].line,
                        msg: "duplicate signal in trigger list".into(),
                    });
                    break;
                }
            }
        }
    }

    // reachability
    fn reached(
        doc: &Doc,
        s: usize,
        targeted: &HashSet<usize>,
        children: &dyn Fn(usize) -> Vec<usize>,
        seen: &mut HashSet<usize>,
    ) -> bool {
        if targeted.contains(&s) {
            return true;
        }
        if !seen.insert(s) {
            return false;
        }
        for c in children(s) {
            if reached(doc, c, targeted, children, seen) {
                return true;
            }
        }
        false
    }
    for &s in &states {
        let mut seen = HashSet::new();
        if !reached(doc, s, &targeted, &children, &mut seen) {
            probs.push(Problem {
                sev: Severity::Warning,
                line: doc.nodes[s].line,
                msg: format!(
                    "state \"{}\" is never entered",
                    attr(doc, s, "name").unwrap_or("?")
                ),
            });
        }
    }

    // tree order
    let mut pre: Vec<usize> = Vec::new();
    fn visit(s: usize, children: &dyn Fn(usize) -> Vec<usize>, pre: &mut Vec<usize>) {
        pre.push(s);
        for c in children(s) {
            visit(c, children, pre);
        }
    }
    for &s in &states {
        let is_top = match attr(doc, s, "super") {
            None => true,
            Some(p) => !local.contains_key(p),
        };
        if is_top {
            visit(s, &children, &mut pre);
        }
    }
    for i in 0..pre.len().min(states.len()) {
        if pre[i] != states[i] {
            probs.push(Problem {
                sev: Severity::Warning,
                line: doc.nodes[states[i]].line,
                msg: format!(
                    "states are not in tree order from here (expected \"{}\")",
                    attr(doc, pre[i], "name").unwrap_or("?")
                ),
            });
            break;
        }
    }
}
