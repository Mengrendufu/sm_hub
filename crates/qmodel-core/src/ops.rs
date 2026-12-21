//! Editing operations as minimal line edits on the model text.
//! Port of js/ops.js from QuantumLeaps/ai-statechart (MIT).

use crate::xml::{self, Doc, Node, attr, kids};
use std::collections::HashSet;
use std::fmt;

/// At 1-based line, delete del lines, insert the lines ins (edits never overlap).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub line: usize,
    pub del: usize,
    pub ins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub text: String,
    pub inverse: Vec<Edit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpError {
    pub msg: String,
}

impl OpError {
    fn new(msg: impl Into<String>) -> Self {
        OpError { msg: msg.into() }
    }
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.msg)
    }
}
impl std::error::Error for OpError {}

pub type OpResult<T> = Result<T, OpError>;

fn parse_doc(text: &str) -> OpResult<Doc> {
    xml::parse(text).map_err(|e| OpError::new(e.msg))
}

fn nlines(text: &str) -> Vec<String> {
    xml::normalize_newlines(text)
        .split('\n')
        .map(|s| s.to_string())
        .collect()
}

fn is_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn set_attr(attrs: &[(String, String)], k: &str, v: Option<&str>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = attrs.iter().filter(|(ak, _)| ak != k).cloned().collect();
    if let Some(v) = v {
        out.push((k.to_string(), v.to_string()));
    }
    out
}

fn retag_node(
    doc: &Doc,
    idx: usize,
    attrs: &[(String, String)],
    self_closed: Option<bool>,
) -> Edit {
    let n = &doc.nodes[idx];
    let head = xml::canonical_head(&n.tag, attrs, self_closed.unwrap_or(n.self_closed));
    Edit {
        line: n.line,
        del: n.tag_end_line - n.line + 1,
        ins: vec![head],
    }
}

fn indent_of(tag: &str) -> &'static str {
    if xml::is_zero(tag) { "" } else { "    " }
}

struct Located {
    doc: Doc,
    #[allow(dead_code)]
    cls: usize,
    machines: Vec<usize>,
    states: Vec<usize>,
}

impl Located {
    fn state(&self, name: &str) -> OpResult<usize> {
        self.states
            .iter()
            .copied()
            .find(|&s| attr(&self.doc, s, "name") == Some(name))
            .ok_or_else(|| OpError::new(format!("no state {}", name)))
    }
}

fn locate(text: &str, cls: Option<&str>) -> OpResult<Located> {
    let doc = parse_doc(text)?;
    fn walk(doc: &Doc, n: usize, classes: &mut Vec<usize>) {
        for &c in &doc.nodes[n].children {
            let tag = doc.nodes[c].tag.as_str();
            if tag == "class" {
                classes.push(c);
            }
            if tag == "package" {
                walk(doc, c, classes);
            }
        }
    }
    let mut classes: Vec<usize> = Vec::new();
    walk(&doc, doc.root, &mut classes);
    let c = match cls {
        Some(name) => classes
            .iter()
            .copied()
            .find(|&x| attr(&doc, x, "name") == Some(name)),
        None => classes.first().copied(),
    }
    .ok_or_else(|| OpError::new(format!("no class {}", cls.unwrap_or(""))))?;
    let machines = kids(&doc, c, "statechart");
    let states: Vec<usize> = machines
        .iter()
        .flat_map(|&m| kids(&doc, m, "state"))
        .collect();
    Ok(Located {
        doc,
        cls: c,
        machines,
        states,
    })
}

fn is_branch(doc: &Doc, n: usize) -> bool {
    matches!(doc.nodes[n].tag.as_str(), "choice" | "else")
}

fn branches_of(doc: &Doc, n: usize) -> Vec<usize> {
    doc.nodes[n]
        .children
        .iter()
        .copied()
        .filter(|&c| is_branch(doc, c))
        .collect()
}

fn target_carriers(doc: &Doc, machines: &[usize]) -> Vec<usize> {
    fn walk(doc: &Doc, n: usize, out: &mut Vec<usize>) {
        for &c in &doc.nodes[n].children {
            if matches!(
                doc.nodes[c].tag.as_str(),
                "initial" | "history" | "tran" | "choice" | "else"
            ) {
                out.push(c);
            }
            walk(doc, c, out);
        }
    }
    let mut out = Vec::new();
    for &m in machines {
        walk(doc, m, &mut out);
    }
    out
}

fn first_line(n: &Node, lines: &[String]) -> usize {
    if n.line > 1
        && lines.get(n.line - 2).map(|s| s.is_empty()).unwrap_or(false)
        && matches!(
            n.tag.as_str(),
            "state" | "attribute" | "operation" | "package" | "class" | "statechart"
        )
    {
        n.line - 1
    } else {
        n.line
    }
}

fn node_at(doc: &Doc, line: usize) -> Option<usize> {
    fn walk(doc: &Doc, n: usize, line: usize, found: &mut Option<usize>) {
        let node = &doc.nodes[n];
        if node.line == line && node.lines.is_none() {
            *found = Some(n);
        }
        for &c in &node.children {
            walk(doc, c, line, found);
        }
    }
    let mut found = None;
    walk(doc, doc.root, line, &mut found);
    found
}

fn machine_of(doc: &Doc, machines: &[usize], s: usize) -> OpResult<usize> {
    machines
        .iter()
        .copied()
        .find(|&m| kids(doc, m, "state").contains(&s))
        .ok_or_else(|| OpError::new("state is not in a state machine"))
}

fn sup_of(doc: &Doc, states: &[usize], x: usize) -> Option<usize> {
    let sup_name = attr(doc, x, "super")?;
    states
        .iter()
        .copied()
        .find(|&y| attr(doc, y, "name") == Some(sup_name))
}

fn in_subtree(doc: &Doc, states: &[usize], x: usize, root: usize) -> bool {
    let mut a = Some(x);
    let mut n = 0usize;
    while let Some(cur) = a {
        if cur == root {
            return true;
        }
        if n > states.len() {
            break;
        }
        n += 1;
        a = sup_of(doc, states, cur);
    }
    false
}

fn subtree_of(doc: &Doc, states: &[usize], root: usize) -> Vec<usize> {
    states
        .iter()
        .copied()
        .filter(|&x| in_subtree(doc, states, x, root))
        .collect()
}

fn subtree_block(
    doc: &Doc,
    sub: &[usize],
    lines: &[String],
    name: &str,
) -> OpResult<(usize, usize)> {
    let ok = sub.iter().enumerate().all(|(i, &x)| {
        i == 0 || first_line(&doc.nodes[x], lines) == doc.nodes[sub[i - 1]].end_line + 1
    });
    if !ok {
        return Err(OpError::new(format!(
            "the substates of {} are not together in the file; restore tree order first",
            name
        )));
    }
    let start = first_line(&doc.nodes[sub[0]], lines);
    let end = doc.nodes[*sub.last().unwrap()].end_line;
    Ok((start, end))
}

fn find_tran(l: &Located, state_name: &str, trig: &str, nth: usize) -> OpResult<usize> {
    let s = l.state(state_name)?;
    kids(&l.doc, s, "tran")
        .into_iter()
        .filter(|&t| attr(&l.doc, t, "trig") == Some(trig))
        .nth(nth)
        .ok_or_else(|| OpError::new(format!("no tran {} in {}", trig, state_name)))
}

fn write_choice_with_guard(guard: &str) -> Vec<String> {
    let mut out = vec![xml::canonical_head("choice", &[], false)];
    out.push(format!(
        "{}<![CDATA[",
        xml::canonical_head("guard", &[], false)
    ));
    for l in guard.split('\n') {
        out.push(l.to_string());
    }
    out.push(format!("{}]]></guard>", indent_of("guard")));
    out.push(format!("{}</choice>", indent_of("choice")));
    out
}

fn delete_children(doc: &Doc, parent: usize, gone: &[usize]) -> Vec<Edit> {
    let pn = &doc.nodes[parent];
    if !gone.is_empty() && pn.children.iter().all(|c| gone.contains(c)) {
        let mut e = retag_node(doc, parent, &pn.attrs, Some(true));
        e.del = pn.end_line - pn.line + 1;
        return vec![e];
    }
    gone.iter()
        .map(|&c| {
            let n = &doc.nodes[c];
            Edit {
                line: n.line,
                del: n.end_line - n.line + 1,
                ins: vec![],
            }
        })
        .collect()
}

// ------------------------------------------------------------- operations --

/// Set the model-level remembered code generation language (root codegen attr).
pub fn set_codegen_language(text: &str, lang: &str) -> OpResult<Vec<Edit>> {
    if !matches!(lang, "C" | "Rust") {
        return Err(OpError::new(format!("unsupported language: {}", lang)));
    }
    let doc = parse_doc(text)?;
    let root = doc.root;
    if doc.nodes[root].tag != "model" {
        return Err(OpError::new("root must be <model>"));
    }
    let attrs = set_attr(&doc.nodes[root].attrs, "codegen", Some(lang));
    Ok(vec![retag_node(&doc, root, &attrs, None)])
}

pub fn rename_state(
    text: &str,
    cls: Option<&str>,
    old_name: &str,
    new_name: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    if !is_name(new_name) {
        return Err(OpError::new(format!("not a name: {}", new_name)));
    }
    if l.states
        .iter()
        .any(|&s| attr(&l.doc, s, "name") == Some(new_name))
    {
        return Err(OpError::new(format!("exists: {}", new_name)));
    }
    let s = l.state(old_name)?;
    let mut edits = vec![retag_node(
        &l.doc,
        s,
        &set_attr(&l.doc.nodes[s].attrs, "name", Some(new_name)),
        None,
    )];
    for &c in &l.states {
        if attr(&l.doc, c, "super") == Some(old_name) {
            edits.push(retag_node(
                &l.doc,
                c,
                &set_attr(&l.doc.nodes[c].attrs, "super", Some(new_name)),
                None,
            ));
        }
    }
    for c in target_carriers(&l.doc, &l.machines) {
        if attr(&l.doc, c, "target") == Some(old_name) {
            edits.push(retag_node(
                &l.doc,
                c,
                &set_attr(&l.doc.nodes[c].attrs, "target", Some(new_name)),
                None,
            ));
        }
    }
    Ok(edits)
}

pub fn set_target(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    trig: &str,
    target: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    l.state(target)?;
    let t = find_tran(&l, state_name, trig, 0)?;
    if !branches_of(&l.doc, t).is_empty() {
        return Err(OpError::new("tran has choices"));
    }
    let attrs = set_attr(
        &set_attr(&l.doc.nodes[t].attrs, "target", Some(target)),
        "via",
        None,
    );
    Ok(vec![retag_node(&l.doc, t, &attrs, None)])
}

pub fn add_tran(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    trig: &str,
    target: Option<&str>,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    if let Some(t) = target {
        l.state(t)?;
    }
    let mut attrs: Vec<(String, String)> = vec![("trig".into(), trig.into())];
    if let Some(t) = target {
        if !t.is_empty() {
            attrs.push(("target".into(), t.into()));
        }
    }
    let line = vec![xml::canonical_head("tran", &attrs, true)];
    if l.doc.nodes[s].self_closed {
        let mut e = retag_node(&l.doc, s, &l.doc.nodes[s].attrs, Some(false));
        e.ins.extend(line);
        e.ins.push(format!("{}</state>", indent_of("state")));
        return Ok(vec![e]);
    }
    let r = xml::rank("state", "tran");
    let before: Vec<usize> = l.doc.nodes[s]
        .children
        .iter()
        .copied()
        .filter(|&c| xml::rank("state", &l.doc.nodes[c].tag) <= r)
        .collect();
    let after = if let Some(&last) = before.last() {
        l.doc.nodes[last].end_line
    } else {
        l.doc.nodes[s].tag_end_line
    };
    Ok(vec![Edit {
        line: after + 1,
        del: 0,
        ins: line,
    }])
}

pub fn add_initial(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    target: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    if !kids(&l.doc, s, "initial").is_empty() {
        return Err(OpError::new(format!(
            "{} already has an initial transition",
            state_name
        )));
    }
    let ts = l.state(target)?;
    let machine = machine_of(&l.doc, &l.machines, s)?;
    let states = kids(&l.doc, machine, "state");
    if !states.contains(&ts) || ts == s || !in_subtree(&l.doc, &states, ts, s) {
        return Err(OpError::new(format!(
            "initial target \"{}\" is not a substate of \"{}\"",
            target, state_name
        )));
    }
    let attrs: Vec<(String, String)> = vec![("target".into(), target.into())];
    let line = vec![xml::canonical_head("initial", &attrs, true)];
    if l.doc.nodes[s].self_closed {
        let mut e = retag_node(&l.doc, s, &l.doc.nodes[s].attrs, Some(false));
        e.ins.extend(line);
        e.ins.push(format!("{}</state>", indent_of("state")));
        return Ok(vec![e]);
    }
    let r = xml::rank("state", "initial");
    let before: Vec<usize> = l.doc.nodes[s]
        .children
        .iter()
        .copied()
        .filter(|&c| xml::rank("state", &l.doc.nodes[c].tag) <= r)
        .collect();
    let after = if let Some(&last) = before.last() {
        l.doc.nodes[last].end_line
    } else {
        l.doc.nodes[s].tag_end_line
    };
    Ok(vec![Edit {
        line: after + 1,
        del: 0,
        ins: line,
    }])
}

pub fn add_top_initial(text: &str, cls: Option<&str>, target: &str) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let machine = *l
        .machines
        .first()
        .ok_or_else(|| OpError::new("no statechart"))?;
    if !kids(&l.doc, machine, "initial").is_empty() {
        return Err(OpError::new("statechart already has an initial transition"));
    }
    let ts = l.state(target)?;
    let states = kids(&l.doc, machine, "state");
    if !states.contains(&ts) {
        return Err(OpError::new(format!(
            "initial target \"{}\" is not in this state machine",
            target
        )));
    }
    let attrs: Vec<(String, String)> = vec![("target".into(), target.into())];
    let line = vec![xml::canonical_head("initial", &attrs, true)];
    Ok(insert_child_block(&l.doc, machine, "initial", line))
}

pub fn delete_tran(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    trig: &str,
    nth: usize,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    let t = find_tran(&l, state_name, trig, nth)?;
    if l.doc.nodes[s].children.len() == 1 {
        let mut e = retag_node(&l.doc, s, &l.doc.nodes[s].attrs, Some(true));
        e.del = l.doc.nodes[s].end_line - l.doc.nodes[s].line + 1;
        return Ok(vec![e]);
    }
    let n = &l.doc.nodes[t];
    Ok(vec![Edit {
        line: n.line,
        del: n.end_line - n.line + 1,
        ins: vec![],
    }])
}

pub fn delete_block(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    kind: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    let b = kids(&l.doc, s, kind)
        .into_iter()
        .next()
        .ok_or_else(|| OpError::new(format!("{} has no {} action", state_name, kind)))?;
    Ok(delete_children(&l.doc, s, &[b]))
}

pub fn move_tran(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    nth: usize,
    dir: i32,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let lines = nlines(text);
    let s = l.state(state_name)?;
    let ts = kids(&l.doc, s, "tran");
    if nth >= ts.len() {
        return Err(OpError::new(format!(
            "no transition {} in {}",
            nth, state_name
        )));
    }
    let j = nth as i32 + dir;
    if j < 0 || j as usize >= ts.len() {
        return Err(OpError::new("no transition to swap with"));
    }
    let j = j as usize;
    let (a, b) = if dir < 0 {
        (ts[j], ts[nth])
    } else {
        (ts[nth], ts[j])
    };
    let an = &l.doc.nodes[a];
    let bn = &l.doc.nodes[b];
    let a_lines: Vec<String> = lines[an.line - 1..an.end_line].to_vec();
    let gap: Vec<String> = lines[an.end_line..bn.line - 1].to_vec();
    let b_lines: Vec<String> = lines[bn.line - 1..bn.end_line].to_vec();
    let mut ins = b_lines;
    ins.extend(gap);
    ins.extend(a_lines);
    Ok(vec![Edit {
        line: an.line,
        del: bn.end_line - an.line + 1,
        ins,
    }])
}

pub fn move_state(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    dir: i32,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let lines = nlines(text);
    let s = l.state(state_name)?;
    let machine = machine_of(&l.doc, &l.machines, s)?;
    let states = kids(&l.doc, machine, "state");
    let sib: Vec<usize> = states
        .iter()
        .copied()
        .filter(|&x| attr(&l.doc, x, "super") == attr(&l.doc, s, "super"))
        .collect();
    let i = sib
        .iter()
        .position(|&x| x == s)
        .ok_or_else(|| OpError::new("state not found"))?;
    let j = i as i32 + dir;
    if j < 0 || j as usize >= sib.len() {
        return Err(OpError::new(format!(
            "{} has no {} sibling",
            state_name,
            if dir < 0 { "previous" } else { "next" }
        )));
    }
    let (a, b) = if dir < 0 {
        (sib[j as usize], s)
    } else {
        (s, sib[j as usize])
    };
    let sub_a = subtree_of(&l.doc, &states, a);
    let sub_b = subtree_of(&l.doc, &states, b);
    let (a_start, a_end) = subtree_block(
        &l.doc,
        &sub_a,
        &lines,
        attr(&l.doc, a, "name").unwrap_or(""),
    )?;
    let (b_start, b_end) = subtree_block(
        &l.doc,
        &sub_b,
        &lines,
        attr(&l.doc, b, "name").unwrap_or(""),
    )?;
    if b_start != a_end + 1 {
        return Err(OpError::new("the states are not in tree order in the file"));
    }
    let mut la: Vec<String> = lines[a_start - 1..a_end].to_vec();
    let mut lb: Vec<String> = lines[b_start - 1..b_end].to_vec();
    let blank_a = la.first().map(|x| x.is_empty()).unwrap_or(false);
    let blank_b = lb.first().map(|x| x.is_empty()).unwrap_or(false);
    if blank_a != blank_b {
        if blank_a {
            la.remove(0);
            lb.insert(0, String::new());
        } else {
            lb.remove(0);
            la.insert(0, String::new());
        }
    }
    let mut ins = lb;
    ins.extend(la);
    Ok(vec![Edit {
        line: a_start,
        del: b_end - a_start + 1,
        ins,
    }])
}

pub fn delete_state(text: &str, cls: Option<&str>, state_name: &str) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let lines = nlines(text);
    let s = l.state(state_name)?;
    let machine = machine_of(&l.doc, &l.machines, s)?;
    let states = kids(&l.doc, machine, "state");
    let sub = subtree_of(&l.doc, &states, s);
    let names: HashSet<String> = sub
        .iter()
        .filter_map(|&x| attr(&l.doc, x, "name").map(|s| s.to_string()))
        .collect();
    let (blk_start, blk_end) = subtree_block(&l.doc, &sub, &lines, state_name)?;
    let inside = |idx: usize| {
        let ln = &l.doc.nodes[idx];
        ln.line >= blk_start && ln.line <= blk_end
    };
    let all = target_carriers(&l.doc, &[machine]);
    let mut gone: Vec<(usize, Vec<usize>)> = Vec::new();
    fn drop_child(gone: &mut Vec<(usize, Vec<usize>)>, p: usize, c: usize) {
        if let Some(entry) = gone.iter_mut().find(|(pp, _)| *pp == p) {
            if !entry.1.contains(&c) {
                entry.1.push(c);
            }
        } else {
            gone.push((p, vec![c]));
        }
    }
    let mut unvia: HashSet<String> = HashSet::new();
    for &c in &all {
        if inside(c) {
            continue;
        }
        let Some(t) = attr(&l.doc, c, "target") else {
            continue;
        };
        if !names.contains(t) {
            continue;
        }
        let Some(p) = l.doc.nodes[c].parent else {
            continue;
        };
        if l.doc.nodes[c].tag == "initial" && l.doc.nodes[p].tag == "statechart" {
            return Err(OpError::new(format!(
                "the initial transition of the state machine goes to {}; retarget it first",
                t
            )));
        }
        if l.doc.nodes[c].tag == "initial" || l.doc.nodes[c].tag == "history" {
            drop_child(&mut gone, p, c);
            if let Some(h) = kids(&l.doc, p, "history").into_iter().next() {
                drop_child(&mut gone, p, h);
                if let Some(pn) = attr(&l.doc, p, "name") {
                    unvia.insert(pn.to_string());
                }
            }
        }
    }
    let mut edits = vec![Edit {
        line: blk_start,
        del: blk_end - blk_start + 1,
        ins: vec![],
    }];
    for (p, cs) in &gone {
        edits.extend(delete_children(&l.doc, *p, cs));
    }
    for &c in &all {
        if inside(c) {
            continue;
        }
        let tag = l.doc.nodes[c].tag.as_str();
        if tag == "initial" || tag == "history" {
            continue;
        }
        if let Some(t) = attr(&l.doc, c, "target") {
            if names.contains(t) {
                let attrs = set_attr(
                    &set_attr(&l.doc.nodes[c].attrs, "target", None),
                    "via",
                    None,
                );
                edits.push(retag_node(&l.doc, c, &attrs, None));
            } else if unvia.contains(t) && attr(&l.doc, c, "via") == Some("history") {
                let attrs = set_attr(&l.doc.nodes[c].attrs, "via", None);
                edits.push(retag_node(&l.doc, c, &attrs, None));
            }
        }
    }
    Ok(edits)
}

pub fn set_block(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    kind: &str,
    content_lines: &[String],
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    let b = kids(&l.doc, s, kind)
        .into_iter()
        .next()
        .ok_or_else(|| OpError::new(format!("no {} in {}", kind, state_name)))?;
    if content_lines.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    let bn = &l.doc.nodes[b];
    if bn.cdata_line == 0 || bn.cdata_line == bn.cdata_end_line {
        return Err(OpError::new(
            "block not in canonical layout; format it first",
        ));
    }
    Ok(vec![Edit {
        line: bn.cdata_line + 1,
        del: bn.cdata_end_line - bn.cdata_line - 1,
        ins: content_lines.to_vec(),
    }])
}

pub fn reparent(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    new_super: Option<&str>,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let lines = nlines(text);
    let s = l.state(state_name)?;
    let machine = machine_of(&l.doc, &l.machines, s)?;
    let states = kids(&l.doc, machine, "state");
    let new_super_idx = match new_super {
        Some(n) => Some(l.state(n)?),
        None => None,
    };
    if let Some(p) = new_super_idx {
        if !states.contains(&p) {
            return Err(OpError::new("other state machine"));
        }
        if in_subtree(&l.doc, &states, p, s) {
            return Err(OpError::new(format!(
                "cycle: {} is inside {}",
                new_super.unwrap_or(""),
                state_name
            )));
        }
    }
    let moved = subtree_of(&l.doc, &states, s);
    let rest: Vec<usize> = states
        .iter()
        .copied()
        .filter(|x| !moved.contains(x))
        .collect();
    let scope: Vec<usize> = match new_super_idx {
        None => rest.clone(),
        Some(p) => rest
            .iter()
            .copied()
            .filter(|&x| in_subtree(&l.doc, &states, x, p))
            .collect(),
    };
    let dest_end = if let Some(&last) = scope.last() {
        l.doc.nodes[last].end_line
    } else {
        let ini = kids(&l.doc, machine, "initial");
        let inode = ini
            .first()
            .ok_or_else(|| OpError::new("state machine has no initial transition"))?;
        l.doc.nodes[*inode].end_line
    };
    let head = retag_node(
        &l.doc,
        s,
        &set_attr(&l.doc.nodes[s].attrs, "super", new_super),
        None,
    );
    let block_start = first_line(&l.doc.nodes[s], &lines);
    let block_end = l.doc.nodes[*moved.last().unwrap()].end_line;
    let contiguous = moved.iter().enumerate().all(|(i, &x)| {
        i == 0 || first_line(&l.doc.nodes[x], &lines) == l.doc.nodes[moved[i - 1]].end_line + 1
    });
    if !contiguous {
        return Err(OpError::new(format!(
            "subtree of {} is not contiguous; restore tree order first",
            state_name
        )));
    }
    if block_start == dest_end + 1 {
        return Ok(vec![head]);
    }
    let mut block: Vec<String> = lines[block_start - 1..block_end].to_vec();
    let pos = l.doc.nodes[s].line - block_start;
    block[pos] = head.ins[0].clone();
    Ok(vec![
        Edit {
            line: block_start,
            del: block_end - block_start + 1,
            ins: vec![],
        },
        Edit {
            line: dest_end + 1,
            del: 0,
            ins: block,
        },
    ])
}

pub fn outdent(text: &str, cls: Option<&str>, state_name: &str) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let lines = nlines(text);
    let s = l.state(state_name)?;
    let p = l
        .states
        .iter()
        .copied()
        .find(|&x| attr(&l.doc, x, "name") == attr(&l.doc, s, "super"));
    let Some(p) = p else {
        return Err(OpError::new(format!(
            "{} is already a top-level state",
            state_name
        )));
    };
    let machine = machine_of(&l.doc, &l.machines, s)?;
    let states = kids(&l.doc, machine, "state");
    let moved = subtree_of(&l.doc, &states, s);
    let rest: Vec<usize> = states
        .iter()
        .copied()
        .filter(|&x| !moved.contains(&x) && in_subtree(&l.doc, &states, x, p))
        .collect();
    let dest_end = l.doc.nodes[*rest
        .last()
        .ok_or_else(|| OpError::new("no outdent destination"))?]
    .end_line;
    let head = retag_node(
        &l.doc,
        s,
        &set_attr(&l.doc.nodes[s].attrs, "super", attr(&l.doc, p, "super")),
        None,
    );
    let block_start = first_line(&l.doc.nodes[s], &lines);
    let block_end = l.doc.nodes[*moved.last().unwrap()].end_line;
    if block_start == dest_end + 1 || dest_end < block_start {
        return Ok(vec![head]);
    }
    let mut block: Vec<String> = lines[block_start - 1..block_end].to_vec();
    let pos = l.doc.nodes[s].line - block_start;
    block[pos] = head.ins[0].clone();
    Ok(vec![
        Edit {
            line: block_start,
            del: block_end - block_start + 1,
            ins: vec![],
        },
        Edit {
            line: dest_end + 1,
            del: 0,
            ins: block,
        },
    ])
}

// -------------------------------------------------------- apply & setAttribute --

pub fn apply(text: &str, edits: &[Edit]) -> OpResult<Applied> {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let mut asc: Vec<Edit> = edits.to_vec();
    asc.sort_by_key(|e| (e.line, e.del));
    for i in 1..asc.len() {
        if asc[i].line < asc[i - 1].line + asc[i - 1].del {
            return Err(OpError::new("overlapping edits"));
        }
    }
    let mut inverse = Vec::new();
    let mut off: isize = 0;
    for e in &asc {
        let start = e.line.saturating_sub(1).min(lines.len());
        let end = (start + e.del).min(lines.len());
        let inv_line = (e.line as isize + off).max(0) as usize;
        inverse.push(Edit {
            line: inv_line,
            del: e.ins.len(),
            ins: lines[start..end].to_vec(),
        });
        off += e.ins.len() as isize - e.del as isize;
    }
    for e in asc.iter().rev() {
        let start = e.line.saturating_sub(1).min(lines.len());
        let end = (start + e.del).min(lines.len());
        lines.splice(start..end, e.ins.iter().cloned());
    }
    Ok(Applied {
        text: lines.join("\n"),
        inverse,
    })
}

pub fn set_attribute(
    text: &str,
    line: usize,
    name: &str,
    value: Option<&str>,
) -> OpResult<Vec<Edit>> {
    set_attributes(text, line, &[(name, value)])
}

pub fn set_attributes(
    text: &str,
    line: usize,
    changes: &[(&str, Option<&str>)],
) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    fn walk(doc: &Doc, n: usize, line: usize, found: &mut Option<usize>) {
        if doc.nodes[n].line == line {
            *found = Some(n);
        }
        for &c in &doc.nodes[n].children {
            walk(doc, c, line, found);
        }
    }
    let mut node = None;
    walk(&doc, doc.root, line, &mut node);
    let Some(n) = node else {
        return Err(OpError::new(format!("no element starts on line {}", line)));
    };
    if doc.nodes[n].lines.is_some() {
        return Err(OpError::new(format!("no element starts on line {}", line)));
    }
    let mut attrs = doc.nodes[n].attrs.clone();
    for (k, v) in changes {
        attrs = set_attr(&attrs, k, *v);
    }
    Ok(vec![retag_node(&doc, n, &attrs, None)])
}

// ---------------------------------------------------------- choice segments --

pub fn add_branch(text: &str, line: usize, guard: Option<&str>) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line)
        .ok_or_else(|| OpError::new("select a transition or a choice segment"))?;
    let tag = doc.nodes[n].tag.as_str();
    if !matches!(tag, "tran" | "choice" | "else") {
        return Err(OpError::new("select a transition or a choice segment"));
    }
    if attr(&doc, n, "target").is_some() {
        return Err(OpError::new(
            "this end goes to a state; a choice segment attaches to a dangling end",
        ));
    }
    let br = branches_of(&doc, n);
    let els = br.iter().copied().find(|&b| doc.nodes[b].tag == "else");
    if guard.is_none() && els.is_some() {
        return Err(OpError::new("this end already has an else segment"));
    }
    if let Some(g) = guard {
        if g.trim().is_empty() {
            return Err(OpError::new("a choice segment needs a guard"));
        }
    }
    let seg_lines = match guard {
        None => vec![xml::canonical_head("else", &[], true)],
        Some(g) => write_choice_with_guard(g),
    };
    if doc.nodes[n].self_closed {
        let mut e = retag_node(&doc, n, &doc.nodes[n].attrs, Some(false));
        e.ins.extend(seg_lines);
        e.ins.push(format!("{}</{}>", indent_of(tag), tag));
        return Ok(vec![e]);
    }
    if guard.is_some() {
        if let Some(els) = els {
            return Ok(vec![Edit {
                line: doc.nodes[els].line,
                del: 0,
                ins: seg_lines,
            }]);
        }
    }
    let last = doc.nodes[n]
        .children
        .last()
        .copied()
        .ok_or_else(|| OpError::new("element has no children"))?;
    Ok(vec![Edit {
        line: doc.nodes[last].end_line + 1,
        del: 0,
        ins: seg_lines,
    }])
}

pub fn delete_branch(text: &str, line: usize) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select a choice segment"))?;
    if !is_branch(&doc, n) {
        return Err(OpError::new("select a choice segment"));
    }
    let p = doc.nodes[n]
        .parent
        .ok_or_else(|| OpError::new("select a choice segment"))?;
    if doc.nodes[p].children.len() == 1 {
        let mut e = retag_node(&doc, p, &doc.nodes[p].attrs, Some(true));
        e.del = doc.nodes[p].end_line - doc.nodes[p].line + 1;
        return Ok(vec![e]);
    }
    let nn = &doc.nodes[n];
    Ok(vec![Edit {
        line: nn.line,
        del: nn.end_line - nn.line + 1,
        ins: vec![],
    }])
}

pub fn move_branch(text: &str, line: usize, dir: i32) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let lines = nlines(text);
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select a choice segment"))?;
    if !is_branch(&doc, n) {
        return Err(OpError::new("select a choice segment"));
    }
    let p = doc.nodes[n]
        .parent
        .ok_or_else(|| OpError::new("select a choice segment"))?;
    let sib = branches_of(&doc, p);
    let i = sib
        .iter()
        .position(|&x| x == n)
        .ok_or_else(|| OpError::new("select a choice segment"))?;
    let j = i as i32 + dir;
    if j < 0 || j as usize >= sib.len() {
        return Err(OpError::new("no segment to swap with"));
    }
    let (a, b) = if dir < 0 {
        (sib[j as usize], n)
    } else {
        (n, sib[j as usize])
    };
    let ta = doc.nodes[a].tag.as_str();
    let tb = doc.nodes[b].tag.as_str();
    if (ta == "choice" && tb == "else") || ta == "else" {
        return Err(OpError::new("the else segment always stays last"));
    }
    let an = &doc.nodes[a];
    let bn = &doc.nodes[b];
    let a_lines: Vec<String> = lines[an.line - 1..an.end_line].to_vec();
    let gap: Vec<String> = lines[an.end_line..bn.line - 1].to_vec();
    let b_lines: Vec<String> = lines[bn.line - 1..bn.end_line].to_vec();
    let mut ins = b_lines;
    ins.extend(gap);
    ins.extend(a_lines);
    Ok(vec![Edit {
        line: an.line,
        del: bn.end_line - an.line + 1,
        ins,
    }])
}

pub fn set_guard(text: &str, line: usize, guard: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n =
        node_at(&doc, line).ok_or_else(|| OpError::new("select a choice segment with a guard"))?;
    if doc.nodes[n].tag != "choice" {
        return Err(OpError::new("select a choice segment with a guard"));
    }
    if guard.trim().is_empty() {
        return Err(OpError::new("a guard cannot be empty"));
    }
    let g = kids(&doc, n, "guard")
        .into_iter()
        .next()
        .ok_or_else(|| OpError::new("guard not in canonical layout; format it first"))?;
    let gn = &doc.nodes[g];
    if gn.cdata_line == 0 || gn.cdata_line == gn.cdata_end_line {
        return Err(OpError::new(
            "guard not in canonical layout; format it first",
        ));
    }
    let content: Vec<String> = guard.split('\n').map(String::from).collect();
    if content.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    Ok(vec![Edit {
        line: gn.cdata_line + 1,
        del: gn.cdata_end_line - gn.cdata_line - 1,
        ins: content,
    }])
}

// ---------------------------------------------------------------- history --

pub fn set_history(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    history_type: Option<&str>,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    let h = kids(&l.doc, s, "history").into_iter().next();
    if let Some(t) = history_type {
        if t != "shallow" && t != "deep" {
            return Err(OpError::new(format!("history type: {}", t)));
        }
    }
    if let Some(h) = h {
        if let Some(t) = history_type {
            let attrs = set_attr(&l.doc.nodes[h].attrs, "type", Some(t));
            return Ok(vec![retag_node(&l.doc, h, &attrs, None)]);
        }
        let hn = &l.doc.nodes[h];
        let mut edits = vec![Edit {
            line: hn.line,
            del: hn.end_line - hn.line + 1,
            ins: vec![],
        }];
        for c in target_carriers(&l.doc, &l.machines) {
            if attr(&l.doc, c, "target") == Some(state_name)
                && attr(&l.doc, c, "via") == Some("history")
            {
                let attrs = set_attr(&l.doc.nodes[c].attrs, "via", None);
                edits.push(retag_node(&l.doc, c, &attrs, None));
            }
        }
        return Ok(edits);
    }
    let Some(t) = history_type else {
        return Ok(vec![]);
    };
    if !l
        .states
        .iter()
        .any(|&x| attr(&l.doc, x, "super") == Some(state_name))
    {
        return Err(OpError::new(format!(
            "{} has no substates: only a composite state has a history",
            state_name
        )));
    }
    let ini = kids(&l.doc, s, "initial").into_iter().next();
    let def = ini.and_then(|i| attr(&l.doc, i, "target"));
    let Some(def) = def else {
        return Err(OpError::new(format!(
            "{} needs an initial transition first (it gives the default target)",
            state_name
        )));
    };
    let attrs: Vec<(String, String)> =
        vec![("type".into(), t.into()), ("target".into(), def.into())];
    let line = vec![xml::canonical_head("history", &attrs, true)];
    let r = xml::rank("state", "history");
    let before: Vec<usize> = l.doc.nodes[s]
        .children
        .iter()
        .copied()
        .filter(|&c| xml::rank("state", &l.doc.nodes[c].tag) <= r)
        .collect();
    let after = if let Some(&last) = before.last() {
        l.doc.nodes[last].end_line
    } else {
        l.doc.nodes[s].tag_end_line
    };
    Ok(vec![Edit {
        line: after + 1,
        del: 0,
        ins: line,
    }])
}

pub fn connect(text: &str, line: usize, target: &str, via: Option<&str>) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line)
        .ok_or_else(|| OpError::new("select a transition or a choice segment"))?;
    let tag = doc.nodes[n].tag.as_str();
    if !matches!(tag, "tran" | "choice" | "else" | "initial" | "history") {
        return Err(OpError::new("select a transition or a choice segment"));
    }
    if !branches_of(&doc, n).is_empty() {
        return Err(OpError::new(
            "this transition has choice segments; connect a segment instead",
        ));
    }
    if via.is_some() {
        if !matches!(tag, "tran" | "choice" | "else") {
            return Err(OpError::new(
                "only a transition or a choice segment can enter a history",
            ));
        }
        let mut c = Some(n);
        while let Some(cur) = c {
            if doc.nodes[cur].tag == "class" {
                break;
            }
            c = doc.nodes[cur].parent;
        }
        let st = c.and_then(|cls| {
            kids(&doc, cls, "statechart")
                .into_iter()
                .flat_map(|m| kids(&doc, m, "state"))
                .find(|&s| attr(&doc, s, "name") == Some(target))
        });
        let Some(st) = st else {
            return Err(OpError::new(format!("no state {}", target)));
        };
        if kids(&doc, st, "history").is_empty() {
            return Err(OpError::new(format!(
                "{} has no history (Shift+H on it adds one)",
                target
            )));
        }
    }
    let attrs = set_attr(
        &set_attr(&doc.nodes[n].attrs, "target", Some(target)),
        "via",
        via,
    );
    Ok(vec![retag_node(&doc, n, &attrs, None)])
}

pub fn lines_touched(edits: &[Edit]) -> usize {
    edits.iter().map(|e| e.del.max(e.ins.len())).sum()
}

// ------------------------------------------- generic block edits (Rust-only extension) --
// Reference ops.js edits action code of tran/choice/else only via the XML text area;
// these two helpers expose the same canonical CDATA edit for any element's child block.

pub fn set_block_at(
    text: &str,
    line: usize,
    tag: &str,
    content_lines: &[String],
) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line)
        .ok_or_else(|| OpError::new(format!("no element starts on line {}", line)))?;
    let b = kids(&doc, n, tag)
        .into_iter()
        .next()
        .ok_or_else(|| OpError::new(format!("no {} in <{}>", tag, doc.nodes[n].tag)))?;
    if content_lines.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    let bn = &doc.nodes[b];
    if bn.cdata_line == 0 || bn.cdata_line == bn.cdata_end_line {
        return Err(OpError::new(
            "block not in canonical layout; format it first",
        ));
    }
    Ok(vec![Edit {
        line: bn.cdata_line + 1,
        del: bn.cdata_end_line - bn.cdata_line - 1,
        ins: content_lines.to_vec(),
    }])
}

pub fn delete_block_at(text: &str, line: usize, tag: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line)
        .ok_or_else(|| OpError::new(format!("no element starts on line {}", line)))?;
    let b = kids(&doc, n, tag)
        .into_iter()
        .next()
        .ok_or_else(|| OpError::new(format!("no {} in <{}>", tag, doc.nodes[n].tag)))?;
    Ok(delete_children(&doc, n, &[b]))
}

/// Set entry/exit block content, adding the block (in canonical position) when the
/// state has none. A self-closing <state .../> becomes <state ...> ... </state>.
pub fn set_or_add_block(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    kind: &str,
    content_lines: &[String],
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    if content_lines.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    if !matches!(kind, "entry" | "exit" | "prologue") {
        return Err(OpError::new(format!("unsupported block: {}", kind)));
    }
    if let Some(b) = kids(&l.doc, s, kind).into_iter().next() {
        let bn = &l.doc.nodes[b];
        if bn.cdata_line == 0 || bn.cdata_line == bn.cdata_end_line {
            return Err(OpError::new(
                "block not in canonical layout; format it first",
            ));
        }
        return Ok(vec![Edit {
            line: bn.cdata_line + 1,
            del: bn.cdata_end_line - bn.cdata_line - 1,
            ins: content_lines.to_vec(),
        }]);
    }
    let mut block: Vec<String> = Vec::new();
    block.push(format!(
        "{}<![CDATA[",
        xml::canonical_head(kind, &[], false)
    ));
    block.extend(content_lines.iter().cloned());
    block.push(format!("{}]]></{}>", indent_of(kind), kind));
    if l.doc.nodes[s].self_closed {
        let mut e = retag_node(&l.doc, s, &l.doc.nodes[s].attrs, Some(false));
        e.ins.extend(block);
        e.ins.push(format!("{}</state>", indent_of("state")));
        return Ok(vec![e]);
    }
    let r = xml::rank("state", kind);
    let before: Vec<usize> = l.doc.nodes[s]
        .children
        .iter()
        .copied()
        .filter(|&c| xml::rank("state", &l.doc.nodes[c].tag) <= r)
        .collect();
    let after = if let Some(&last) = before.last() {
        l.doc.nodes[last].end_line
    } else {
        l.doc.nodes[s].tag_end_line
    };
    Ok(vec![Edit {
        line: after + 1,
        del: 0,
        ins: block,
    }])
}

/// Auto-sync a state's entry/exit block with edited content:
/// non-empty (contains a non-whitespace line) -> replace/add the block;
/// empty/whitespace-only -> delete the block if present (no-op otherwise).
pub fn sync_state_block(
    text: &str,
    cls: Option<&str>,
    state_name: &str,
    kind: &str,
    content_lines: &[String],
) -> OpResult<Vec<Edit>> {
    if !matches!(kind, "entry" | "exit" | "prologue") {
        return Err(OpError::new(format!("unsupported block: {}", kind)));
    }
    if content_lines.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    let nonempty = content_lines.iter().any(|l| !l.trim().is_empty());
    if nonempty {
        return set_or_add_block(text, cls, state_name, kind, content_lines);
    }
    let l = locate(text, cls)?;
    let s = l.state(state_name)?;
    if let Some(b) = kids(&l.doc, s, kind).into_iter().next() {
        Ok(delete_children(&l.doc, s, &[b]))
    } else {
        Ok(vec![])
    }
}

/// Auto-sync an action/guard block of the element starting on \`line\`:
/// non-empty -> replace or add the block (canonical position, self-closing parent expands);
/// empty/whitespace-only -> delete the block if present (no-op otherwise).
pub fn sync_block_at(
    text: &str,
    line: usize,
    tag: &str,
    content_lines: &[String],
) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line)
        .ok_or_else(|| OpError::new(format!("no element starts on line {}", line)))?;
    if !matches!(tag, "action" | "guard" | "code") {
        return Err(OpError::new(format!("unsupported block: {}", tag)));
    }
    if content_lines.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    let nonempty = content_lines.iter().any(|l| !l.trim().is_empty());
    let existing = kids(&doc, n, tag).into_iter().next();
    match (existing, nonempty) {
        (Some(b), true) => {
            let bn = &doc.nodes[b];
            if bn.cdata_line == 0 || bn.cdata_line == bn.cdata_end_line {
                return Err(OpError::new(
                    "block not in canonical layout; format it first",
                ));
            }
            Ok(vec![Edit {
                line: bn.cdata_line + 1,
                del: bn.cdata_end_line - bn.cdata_line - 1,
                ins: content_lines.to_vec(),
            }])
        }
        (Some(b), false) => Ok(delete_children(&doc, n, &[b])),
        (None, false) => Ok(vec![]),
        (None, true) => {
            let parent_tag = doc.nodes[n].tag.clone();
            let mut block: Vec<String> = Vec::new();
            block.push(format!("{}<![CDATA[", xml::canonical_head(tag, &[], false)));
            block.extend(content_lines.iter().cloned());
            block.push(format!("{}]]></{}>", indent_of(tag), tag));
            if doc.nodes[n].self_closed {
                let mut e = retag_node(&doc, n, &doc.nodes[n].attrs, Some(false));
                e.ins.extend(block);
                e.ins
                    .push(format!("{}</{}>", indent_of(&parent_tag), parent_tag));
                return Ok(vec![e]);
            }
            let r = xml::rank(&parent_tag, tag);
            let before: Vec<usize> = doc.nodes[n]
                .children
                .iter()
                .copied()
                .filter(|&c| xml::rank(&parent_tag, &doc.nodes[c].tag) <= r)
                .collect();
            let after = if let Some(&last) = before.last() {
                doc.nodes[last].end_line
            } else {
                doc.nodes[n].tag_end_line
            };
            Ok(vec![Edit {
                line: after + 1,
                del: 0,
                ins: block,
            }])
        }
    }
}

// ------------------------------------------------ add / rename structure (v1) --

fn insert_child_block(
    doc: &Doc,
    parent: usize,
    child_tag: &str,
    child_lines: Vec<String>,
) -> Vec<Edit> {
    let pn = &doc.nodes[parent];
    if pn.self_closed {
        let mut e = retag_node(doc, parent, &pn.attrs, Some(false));
        e.ins.extend(child_lines);
        if pn.tag == "model" {
            e.ins.push(String::new());
        }
        e.ins.push(format!("{}</{}>", indent_of(&pn.tag), pn.tag));
        return vec![e];
    }
    let r = xml::rank(&pn.tag, child_tag);
    let before: Vec<usize> = pn
        .children
        .iter()
        .copied()
        .filter(|&c| xml::rank(&pn.tag, &doc.nodes[c].tag) <= r)
        .collect();
    let after = if let Some(&last) = before.last() {
        doc.nodes[last].end_line
    } else {
        pn.tag_end_line
    };
    vec![Edit {
        line: after + 1,
        del: 0,
        ins: child_lines,
    }]
}

pub fn add_state(
    text: &str,
    cls: Option<&str>,
    super_name: Option<&str>,
    name: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    if !is_name(name) {
        return Err(OpError::new(format!("not a name: {}", name)));
    }
    if l.states
        .iter()
        .any(|&s| attr(&l.doc, s, "name") == Some(name))
    {
        return Err(OpError::new(format!("exists: {}", name)));
    }
    let sup_idx = match super_name {
        Some(sup) => Some(l.state(sup)?),
        None => None,
    };
    let machine = match sup_idx {
        Some(sup) => l
            .machines
            .iter()
            .copied()
            .find(|&m| kids(&l.doc, m, "state").contains(&sup))
            .ok_or_else(|| OpError::new("state is not in a state machine"))?,
        None => *l
            .machines
            .first()
            .ok_or_else(|| OpError::new("no statechart"))?,
    };
    let states = kids(&l.doc, machine, "state");
    let anchor = match sup_idx {
        Some(sup) => {
            let subtree: Vec<usize> = states
                .iter()
                .copied()
                .filter(|&x| in_subtree(&l.doc, &states, x, sup))
                .collect();
            l.doc.nodes[*subtree.last().unwrap()].end_line
        }
        None => {
            if let Some(&last) = states.last() {
                l.doc.nodes[last].end_line
            } else if let Some(i) = kids(&l.doc, machine, "initial").into_iter().next() {
                l.doc.nodes[i].end_line
            } else {
                l.doc.nodes[machine].tag_end_line
            }
        }
    };
    let mut attrs: Vec<(String, String)> = vec![("name".into(), name.into())];
    if let Some(sup) = super_name {
        attrs.push(("super".into(), sup.into()));
    }
    let head = xml::canonical_head("state", &attrs, true);
    Ok(vec![Edit {
        line: anchor + 1,
        del: 0,
        ins: vec![String::new(), head],
    }])
}

fn all_classes(doc: &Doc) -> Vec<usize> {
    fn walk(doc: &Doc, n: usize, out: &mut Vec<usize>) {
        for &c in &doc.nodes[n].children {
            if doc.nodes[c].tag == "class" {
                out.push(c);
            } else if doc.nodes[c].tag == "package" {
                walk(doc, c, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(doc, doc.root, &mut out);
    out
}

fn find_package(doc: &Doc, wanted: Option<&str>) -> OpResult<usize> {
    fn walk(doc: &Doc, n: usize, wanted: Option<&str>, out: &mut Option<usize>) {
        if out.is_some() {
            return;
        }
        for &c in &doc.nodes[n].children {
            if doc.nodes[c].tag == "package" {
                if wanted.is_none() || xml::attr(doc, c, "name") == wanted {
                    *out = Some(c);
                    return;
                }
                walk(doc, c, wanted, out);
            }
        }
    }
    let mut out = None;
    walk(doc, doc.root, wanted, &mut out);
    out.ok_or_else(|| OpError::new(format!("no package {}", wanted.unwrap_or(""))))
}

fn add_package_child(doc: &Doc, parent: usize, name: &str) -> OpResult<Vec<Edit>> {
    let name = name.trim();
    if !is_name(name) {
        return Err(OpError::new(format!("not a name: {}", name)));
    }
    if kids(doc, parent, "package")
        .iter()
        .any(|&p| attr(doc, p, "name") == Some(name))
    {
        return Err(OpError::new(format!("exists: {}", name)));
    }
    let attrs: Vec<(String, String)> = vec![("name".into(), name.into())];
    let head = xml::canonical_head("package", &attrs, true);
    Ok(insert_child_block(
        doc,
        parent,
        "package",
        vec![String::new(), head],
    ))
}

pub fn add_package(text: &str, parent_package: Option<&str>, name: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let parent = match parent_package {
        Some(p) => find_package(&doc, Some(p))?,
        None => doc.root,
    };
    add_package_child(&doc, parent, name)
}

/// Add a package under the package starting on `parent_line`, or under the
/// model root when `parent_line` is `None`.
pub fn add_package_at(text: &str, parent_line: Option<usize>, name: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let parent = match parent_line {
        Some(line) => {
            let n = node_at(&doc, line).ok_or_else(|| OpError::new("select a package"))?;
            if doc.nodes[n].tag != "package" {
                return Err(OpError::new("select a package"));
            }
            n
        }
        None => doc.root,
    };
    add_package_child(&doc, parent, name)
}

fn add_class_child(doc: &Doc, package: usize, class_name: &str) -> OpResult<Vec<Edit>> {
    if doc.nodes[package].tag != "package" {
        return Err(OpError::new("select a package"));
    }
    if !is_name(class_name) {
        return Err(OpError::new(format!("not a name: {}", class_name)));
    }
    if all_classes(doc)
        .iter()
        .any(|&c| attr(doc, c, "name") == Some(class_name))
    {
        return Err(OpError::new(format!("exists: {}", class_name)));
    }
    let attrs: Vec<(String, String)> = vec![("name".into(), class_name.into())];
    let lines = vec![String::new(), xml::canonical_head("class", &attrs, true)];
    Ok(insert_child_block(doc, package, "class", lines))
}

fn add_statechart_child(doc: &Doc, cls: usize) -> OpResult<Vec<Edit>> {
    if doc.nodes[cls].tag != "class" {
        return Err(OpError::new("select a class"));
    }
    if !kids(doc, cls, "statechart").is_empty() {
        return Err(OpError::new("class already has a statechart"));
    }
    let lines = vec![
        String::new(),
        "<statechart>".into(),
        "    <initial target=\"idle\"/>".into(),
        String::new(),
        "<state name=\"idle\"/>".into(),
        "</statechart>".into(),
    ];
    Ok(insert_child_block(doc, cls, "statechart", lines))
}

/// Add a starter statechart (initial + idle state) to a class.
pub fn add_statechart(text: &str, class: Option<&str>) -> OpResult<Vec<Edit>> {
    let l = locate(text, class)?;
    add_statechart_child(&l.doc, l.cls)
}

/// Add a starter statechart to the class starting on `class_line`.
pub fn add_statechart_at(text: &str, class_line: usize) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let cls = node_at(&doc, class_line).ok_or_else(|| OpError::new("select a class"))?;
    add_statechart_child(&doc, cls)
}

pub fn add_class(text: &str, package: Option<&str>, class_name: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let pkg = find_package(&doc, package)?;
    add_class_child(&doc, pkg, class_name)
}

/// Add a class under the package starting on `package_line`.
pub fn add_class_at(text: &str, package_line: usize, class_name: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let pkg = node_at(&doc, package_line).ok_or_else(|| OpError::new("select a package"))?;
    add_class_child(&doc, pkg, class_name)
}

pub fn rename_package(text: &str, old_name: &str, new_name: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let new_name = new_name.trim();
    if !is_name(new_name) {
        return Err(OpError::new(format!("not a name: {}", new_name)));
    }
    let pkg = find_package(&doc, Some(old_name))?;
    if new_name == old_name {
        return Ok(vec![]);
    }
    let parent = doc.nodes[pkg].parent.unwrap_or(doc.root);
    if kids(&doc, parent, "package")
        .iter()
        .any(|&p| p != pkg && attr(&doc, p, "name") == Some(new_name))
    {
        return Err(OpError::new(format!("exists: {}", new_name)));
    }
    let attrs = set_attr(&doc.nodes[pkg].attrs, "name", Some(new_name));
    Ok(vec![retag_node(&doc, pkg, &attrs, None)])
}

pub fn rename_class(text: &str, old_name: &str, new_name: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    if !is_name(new_name) {
        return Err(OpError::new(format!("not a name: {}", new_name)));
    }
    let cls = all_classes(&doc)
        .into_iter()
        .find(|&c| attr(&doc, c, "name") == Some(old_name))
        .ok_or_else(|| OpError::new(format!("no class {}", old_name)))?;
    if new_name != old_name
        && all_classes(&doc)
            .iter()
            .any(|&c| attr(&doc, c, "name") == Some(new_name))
    {
        return Err(OpError::new(format!("exists: {}", new_name)));
    }
    if new_name == old_name {
        return Ok(vec![]);
    }
    let attrs = set_attr(&doc.nodes[cls].attrs, "name", Some(new_name));
    Ok(vec![retag_node(&doc, cls, &attrs, None)])
}

fn validate_file_path(path: &str) -> OpResult<()> {
    let p = path.trim();
    if p.is_empty() {
        return Err(OpError::new("file path is empty"));
    }
    if p.starts_with('/') || p.starts_with(char::from(92u8)) || p.contains(char::from(92u8)) {
        return Err(OpError::new("file path must be relative and use /"));
    }
    if p.chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return Err(OpError::new("file path has invalid characters"));
    }
    let body = p.trim_end_matches('/');
    if body.is_empty() {
        return Err(OpError::new("file path is empty"));
    }
    for seg in body.split('/') {
        if seg.is_empty() {
            return Err(OpError::new("file path has invalid segments"));
        }
    }
    Ok(())
}

pub fn add_file(text: &str, path: &str, content_lines: &[String]) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let path = path.trim();
    validate_file_path(path)?;
    if content_lines.iter().any(|l| l.contains("]]>")) {
        return Err(OpError::new("\"]]>\" in code"));
    }
    let exists = doc
        .nodes
        .iter()
        .enumerate()
        .any(|(i, n)| n.tag == "file" && attr(&doc, i, "path") == Some(path));
    if exists {
        return Err(OpError::new(format!("exists: {}", path)));
    }
    let attrs: Vec<(String, String)> = vec![("path".into(), path.into())];
    let mut lines = vec![
        String::new(),
        xml::canonical_head("file", &attrs, false),
        format!("{}<![CDATA[", xml::canonical_head("text", &[], false)),
    ];
    lines.extend(content_lines.iter().cloned());
    lines.push(format!("{}]]></text>", indent_of("text")));
    lines.push("</file>".into());
    Ok(insert_child_block(&doc, doc.root, "file", lines))
}

pub fn add_folder(text: &str, folder: &str) -> OpResult<Vec<Edit>> {
    let mut p = folder.trim().to_string();
    if !p.ends_with('/') {
        p.push('/');
    }
    add_file(text, &p, &[])
}

pub fn rename_file(text: &str, line: usize, new_path: &str) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let new_path = new_path.trim();
    validate_file_path(new_path)?;
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select a file"))?;
    if doc.nodes[n].tag != "file" {
        return Err(OpError::new("select a file"));
    }
    if attr(&doc, n, "path") == Some(new_path) {
        return Ok(vec![]);
    }
    let dup = doc
        .nodes
        .iter()
        .enumerate()
        .any(|(i, x)| i != n && x.tag == "file" && attr(&doc, i, "path") == Some(new_path));
    if dup {
        return Err(OpError::new(format!("exists: {}", new_path)));
    }
    let attrs = set_attr(&doc.nodes[n].attrs, "path", Some(new_path));
    Ok(vec![retag_node(&doc, n, &attrs, None)])
}

pub fn delete_file(text: &str, line: usize) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select a file"))?;
    if doc.nodes[n].tag != "file" {
        return Err(OpError::new("select a file"));
    }
    let lines = nlines(text);
    let node = &doc.nodes[n];
    let start = if node.line > 1
        && lines
            .get(node.line - 2)
            .map(|s| s.is_empty())
            .unwrap_or(false)
    {
        node.line - 1
    } else {
        node.line
    };
    Ok(vec![Edit {
        line: start,
        del: node.end_line - start + 1,
        ins: vec![],
    }])
}

pub fn move_attribute(text: &str, line: usize, dir: i32) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let lines = nlines(text);
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select an attribute"))?;
    if doc.nodes[n].tag != "attribute" {
        return Err(OpError::new("select an attribute"));
    }
    let parent = doc.nodes[n]
        .parent
        .ok_or_else(|| OpError::new("select an attribute"))?;
    let attrs: Vec<usize> = doc.nodes[parent]
        .children
        .iter()
        .copied()
        .filter(|&c| doc.nodes[c].tag == "attribute")
        .collect();
    let idx = attrs
        .iter()
        .position(|&x| x == n)
        .ok_or_else(|| OpError::new("select an attribute"))?;
    let j = idx as i32 + dir;
    if j < 0 || j as usize >= attrs.len() {
        return Err(OpError::new("no attribute to swap with"));
    }
    let j = j as usize;
    let (a, b) = if dir < 0 {
        (attrs[j], attrs[idx])
    } else {
        (attrs[idx], attrs[j])
    };
    let an = &doc.nodes[a];
    let bn = &doc.nodes[b];
    let a_lines: Vec<String> = lines[an.line - 1..an.end_line].to_vec();
    let gap: Vec<String> = lines[an.end_line..bn.line - 1].to_vec();
    let b_lines: Vec<String> = lines[bn.line - 1..bn.end_line].to_vec();
    let mut ins = b_lines;
    ins.extend(gap);
    ins.extend(a_lines);
    Ok(vec![Edit {
        line: an.line,
        del: bn.end_line - an.line + 1,
        ins,
    }])
}

fn delete_model_node_edit(doc: &Doc, lines: &[String], node: usize) -> OpResult<Vec<Edit>> {
    let n = &doc.nodes[node];
    let parent = n
        .parent
        .ok_or_else(|| OpError::new("cannot delete model root"))?;
    let has_sibling = doc.nodes[parent].children.iter().any(|&c| c != node);
    if !has_sibling
        && matches!(
            doc.nodes[parent].tag.as_str(),
            "model" | "package" | "class"
        )
    {
        let p = &doc.nodes[parent];
        let mut e = retag_node(doc, parent, &p.attrs, Some(true));
        e.del = p.end_line - p.line + 1;
        return Ok(vec![e]);
    }
    let start = first_line(n, lines);
    Ok(vec![Edit {
        line: start,
        del: n.end_line - start + 1,
        ins: vec![],
    }])
}

/// Delete a package, class, statechart, attribute or operation by its start line.
/// Empty parents collapse to self-closing elements; an empty model stays valid.
pub fn delete_model_node(text: &str, line: usize) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let node = node_at(&doc, line).ok_or_else(|| OpError::new("select a model element"))?;
    if !matches!(
        doc.nodes[node].tag.as_str(),
        "package" | "class" | "statechart" | "attribute" | "operation"
    ) {
        return Err(OpError::new(
            "select a package, class, statechart, attribute, or operation",
        ));
    }
    let lines = nlines(text);
    delete_model_node_edit(&doc, &lines, node)
}

pub fn delete_attribute(text: &str, line: usize) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select an attribute"))?;
    if doc.nodes[n].tag != "attribute" {
        return Err(OpError::new("select an attribute"));
    }
    let lines = nlines(text);
    delete_model_node_edit(&doc, &lines, n)
}

pub fn delete_operation(text: &str, line: usize) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let n = node_at(&doc, line).ok_or_else(|| OpError::new("select an operation"))?;
    if doc.nodes[n].tag != "operation" {
        return Err(OpError::new("select an operation"));
    }
    let lines = nlines(text);
    delete_model_node_edit(&doc, &lines, n)
}

fn add_member_child(
    doc: &Doc,
    cls: usize,
    tag: &str,
    name: &str,
    type_name: &str,
    visibility: &str,
) -> OpResult<Vec<Edit>> {
    if doc.nodes[cls].tag != "class" {
        return Err(OpError::new("select a class"));
    }
    if !is_name(name) {
        return Err(OpError::new(format!("not a name: {}", name)));
    }
    if type_name.trim().is_empty() {
        return Err(OpError::new(format!("{} type is empty", tag)));
    }
    let dup = doc.nodes[cls].children.iter().any(|&c| {
        matches!(doc.nodes[c].tag.as_str(), "attribute" | "operation")
            && attr(doc, c, "name") == Some(name)
    });
    if dup {
        return Err(OpError::new(format!("exists: {}", name)));
    }
    let attrs: Vec<(String, String)> = vec![
        ("name".into(), name.into()),
        ("type".into(), type_name.trim().into()),
        ("visibility".into(), visibility.into()),
    ];
    let head = xml::canonical_head(tag, &attrs, true);
    Ok(insert_child_block(doc, cls, tag, vec![String::new(), head]))
}

pub fn add_attribute(
    text: &str,
    cls: Option<&str>,
    name: &str,
    type_name: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    add_member_child(&l.doc, l.cls, "attribute", name, type_name, "private")
}

/// Add an attribute under the class starting on `class_line`.
pub fn add_attribute_at(
    text: &str,
    class_line: usize,
    name: &str,
    type_name: &str,
) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let cls = node_at(&doc, class_line).ok_or_else(|| OpError::new("select a class"))?;
    add_member_child(&doc, cls, "attribute", name, type_name, "private")
}

pub fn add_operation(
    text: &str,
    cls: Option<&str>,
    name: &str,
    type_name: &str,
) -> OpResult<Vec<Edit>> {
    let l = locate(text, cls)?;
    add_member_child(&l.doc, l.cls, "operation", name, type_name, "public")
}

/// Add an operation under the class starting on `class_line`.
pub fn add_operation_at(
    text: &str,
    class_line: usize,
    name: &str,
    type_name: &str,
) -> OpResult<Vec<Edit>> {
    let doc = parse_doc(text)?;
    let cls = node_at(&doc, class_line).ok_or_else(|| OpError::new("select a class"))?;
    add_member_child(&doc, cls, "operation", name, type_name, "public")
}
