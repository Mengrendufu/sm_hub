//! Linear statechart layout structure (port of layoutModel() in index.html).
//! Pure structure: rows, labels, links, shared-lane nets and lane indices.
//! Text measurement (label width -> lane0) stays in the UI layer.

use crate::xml::*;
use std::collections::{HashMap, HashSet};

pub const ROW: f32 = 24.0;
pub const INDENT: f32 = 26.0;
pub const MARGIN: f32 = 16.0;
pub const LANE_GAP: f32 = 14.0;
/// Max raw characters shown for a guard condition in the HSM view.
pub const GUARD_DISPLAY_MAX: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Model,
    Package,
    Folder,
    Class,
    Attribute,
    Operation,
    Statechart,
    File,
    State,
    Entry,
    Exit,
    Initial,
    History,
    Tran,
    Branch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartStyle {
    MatterName,
    MatterDetail,
    StateName,
    Trig,
    TrigCatchAll,
    TrigBrief,
    BriefCode,
    Label,
    Code,
    None,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub text: String,
    pub style: PartStyle,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub kind: RowKind,
    pub node: usize,
    pub depth: usize,
    pub orphan: bool,
    pub has_choice: bool,
    pub parent_row: Option<usize>,
    pub tparent_row: Option<usize>,
    pub class: Option<usize>,
    pub folded: bool,
    pub can_fold: bool,
    pub key: String,
    pub parts: Vec<Part>,
    pub internal: bool,
    pub unresolved: bool,
    pub lead: f32,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub row: usize,
    pub target_row: usize,
    pub target_name: String,
    pub via_history: bool,
    pub hist_type: Option<String>,
    pub lo: usize,
    pub hi: usize,
    pub lane: usize,
    pub net: usize,
}

#[derive(Clone, Debug)]
pub struct Net {
    pub members: Vec<usize>,
    pub lo: usize,
    pub hi: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub rows: Vec<Row>,
    pub links: Vec<Link>,
    pub nets: Vec<Net>,
    pub lane_count: usize,
}

#[derive(Clone, Debug)]
struct ClassInfo {
    node: usize,
    #[allow(dead_code)]
    name: String,
    sc: Option<usize>,
    states: Vec<usize>,
    by_name: HashMap<String, usize>,
}

pub fn is_tran_row(kind: RowKind) -> bool {
    matches!(
        kind,
        RowKind::Initial | RowKind::History | RowKind::Tran | RowKind::Branch
    )
}

fn ord_among_same_tag(doc: &Doc, idx: usize) -> usize {
    let Some(p) = doc.nodes[idx].parent else {
        return 0;
    };
    doc.nodes[p]
        .children
        .iter()
        .copied()
        .filter(|&c| doc.nodes[c].tag == doc.nodes[idx].tag)
        .position(|c| c == idx)
        .unwrap_or(0)
}

pub fn node_key(doc: &Doc, idx: usize) -> String {
    let mut path: Vec<String> = Vec::new();
    let mut cur = Some(idx);
    while let Some(i) = cur {
        let n = &doc.nodes[i];
        if n.tag == "model" {
            break;
        }
        let name = attr(doc, i, "name")
            .or_else(|| attr(doc, i, "path"))
            .or_else(|| attr(doc, i, "trig"));
        let seg = match name {
            Some(v) => format!("{}:{}", n.tag, v),
            None => format!("{}#{}", n.tag, ord_among_same_tag(doc, i)),
        };
        path.push(seg);
        cur = n.parent;
    }
    path.reverse();
    path.join("/")
}

fn build_keys(doc: &Doc) -> HashMap<usize, String> {
    let mut keys = HashMap::new();
    for i in 0..doc.nodes.len() {
        keys.insert(i, node_key(doc, i));
    }
    keys
}

fn collect_classes(doc: &Doc) -> Vec<ClassInfo> {
    fn walk_pkg(doc: &Doc, p: usize, out: &mut Vec<ClassInfo>) {
        for &c in &doc.nodes[p].children {
            if doc.nodes[c].tag == "class" {
                let name = attr(doc, c, "name").unwrap_or("").to_string();
                let sc = kids(doc, c, "statechart").into_iter().next();
                let states = sc.map(|m| kids(doc, m, "state")).unwrap_or_default();
                let mut by_name = HashMap::new();
                for &s in &states {
                    if let Some(n) = attr(doc, s, "name") {
                        by_name.insert(n.to_string(), s);
                    }
                }
                out.push(ClassInfo {
                    node: c,
                    name,
                    sc,
                    states,
                    by_name,
                });
            } else if doc.nodes[c].tag == "package" {
                walk_pkg(doc, c, out);
            }
        }
    }
    let mut out = Vec::new();
    walk_pkg(doc, doc.root, &mut out);
    out
}

struct Hierarchy {
    tops: Vec<usize>,
    children_of: HashMap<usize, Vec<usize>>,
    orphans: HashSet<usize>,
}

fn build_hierarchy(doc: &Doc, info: &ClassInfo) -> Hierarchy {
    let mut children_of: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut tops: Vec<usize> = Vec::new();
    let mut orphans: HashSet<usize> = HashSet::new();
    for &s in &info.states {
        let p = attr(doc, s, "super");
        let ps = p.and_then(|n| info.by_name.get(n).copied());
        if p.is_some() && ps.is_none() {
            orphans.insert(s);
        }
        if let Some(ps) = ps {
            if ps != s {
                children_of.entry(ps).or_default().push(s);
            } else {
                tops.push(s);
            }
        } else {
            tops.push(s);
        }
    }
    let mut reach: HashSet<usize> = HashSet::new();
    fn walk(s: usize, children_of: &HashMap<usize, Vec<usize>>, reach: &mut HashSet<usize>) {
        if !reach.insert(s) {
            return;
        }
        if let Some(cs) = children_of.get(&s) {
            for &c in cs {
                walk(c, children_of, reach);
            }
        }
    }
    for &s in &tops {
        walk(s, &children_of, &mut reach);
    }
    for &s in &info.states {
        if !reach.contains(&s) {
            orphans.insert(s);
            tops.push(s);
            walk(s, &children_of, &mut reach);
        }
    }
    Hierarchy {
        tops,
        children_of,
        orphans,
    }
}

fn visible_state(
    doc: &Doc,
    folded: &HashSet<String>,
    keys: &HashMap<usize, String>,
    info: &ClassInfo,
    s: usize,
) -> usize {
    let mut v = s;
    let mut seen: HashSet<usize> = HashSet::new();
    seen.insert(s);
    let mut p = attr(doc, s, "super").and_then(|n| info.by_name.get(n).copied());
    while let Some(ps) = p {
        if !seen.insert(ps) {
            break;
        }
        if folded.contains(&keys[&ps]) {
            v = ps;
        }
        p = attr(doc, ps, "super").and_then(|n| info.by_name.get(n).copied());
    }
    v
}

/// Raw display for guard conditions: first non-empty line only, bounded by
/// GUARD_DISPLAY_MAX (never try to render the whole multiline block).
fn guard_display(text: &str) -> String {
    let first = text
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if first.chars().count() <= GUARD_DISPLAY_MAX {
        return first.to_string();
    }
    let mut out: String = first.chars().take(GUARD_DISPLAY_MAX).collect();
    out.push_str("...");
    out
}

fn make_parts(
    doc: &Doc,
    kind: RowKind,
    idx: usize,
    folded: bool,
    show_actions: bool,
    hide_code: bool,
) -> Vec<Part> {
    let dots = if folded { " ..." } else { "" };
    let _ = (show_actions, hide_code);
    let part = |text: String, style: PartStyle| Part { text, style };
    let action_text = |idx: usize, kind: RowKind| -> Option<String> {
        if matches!(kind, RowKind::Entry | RowKind::Exit) {
            doc.nodes[idx].lines.as_ref().map(|l| l.join("\n"))
        } else {
            block_text(doc, idx, "action")
        }
    };
    // HSM view only shows whether an element has content: empty -> nothing,
    // non-empty -> a single "/" marker (never the code/comment details).
    let act_for = |idx: usize, kind: RowKind| -> (String, PartStyle) {
        let has_content = action_text(idx, kind)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if has_content {
            (" /".to_string(), PartStyle::BriefCode)
        } else {
            (String::new(), PartStyle::Code)
        }
    };
    match kind {
        RowKind::Model => vec![
            part("model".into(), PartStyle::MatterName),
            part("  qmodel-1".into(), PartStyle::MatterDetail),
        ],
        RowKind::Package => vec![
            part(
                format!("{}{}", attr(doc, idx, "name").unwrap_or(""), dots),
                PartStyle::MatterName,
            ),
            part("  package".into(), PartStyle::MatterDetail),
        ],
        RowKind::Class => vec![part(
            format!("{}{}", attr(doc, idx, "name").unwrap_or(""), dots),
            PartStyle::MatterName,
        )],
        RowKind::Attribute => vec![
            part(
                attr(doc, idx, "name").unwrap_or("").to_string(),
                PartStyle::MatterName,
            ),
            part(
                format!(" : {}", attr(doc, idx, "type").unwrap_or("")),
                PartStyle::MatterDetail,
            ),
        ],
        RowKind::Operation => vec![
            part(
                format!("{}()", attr(doc, idx, "name").unwrap_or("")),
                PartStyle::MatterName,
            ),
            part(
                format!(" : {}", attr(doc, idx, "type").unwrap_or("")),
                PartStyle::MatterDetail,
            ),
        ],
        RowKind::Statechart => vec![
            part(format!("SM{}", dots), PartStyle::MatterName),
            part("  statechart".into(), PartStyle::MatterDetail),
        ],
        RowKind::Folder => vec![],
        RowKind::File => {
            let path = attr(doc, idx, "path").unwrap_or("");
            let name = path.rsplit('/').next().unwrap_or(path);
            vec![
                part(name.to_string(), PartStyle::MatterName),
                part("  file".into(), PartStyle::MatterDetail),
            ]
        }
        RowKind::State => vec![part(
            format!("{}{}", attr(doc, idx, "name").unwrap_or(""), dots),
            PartStyle::StateName,
        )],
        RowKind::Entry => {
            let (act, st) = act_for(idx, kind);
            vec![part("entry".into(), PartStyle::Trig), part(act, st)]
        }
        RowKind::Exit => {
            let (act, st) = act_for(idx, kind);
            vec![part("exit".into(), PartStyle::Trig), part(act, st)]
        }
        RowKind::Initial | RowKind::History => {
            let (act, st) = act_for(idx, kind);
            let act = if act == " /" { "/".to_string() } else { act };
            vec![part(String::new(), PartStyle::Code), part(act, st)]
        }
        RowKind::Tran => {
            let tg = attr(doc, idx, "trig").unwrap_or("?");
            let style = if tg == CATCH_ALL {
                PartStyle::TrigCatchAll
            } else {
                PartStyle::Trig
            };
            let (act, st) = act_for(idx, kind);
            vec![part(format!("{}{}", tg, dots), style), part(act, st)]
        }
        RowKind::Branch => {
            let (g, style) = if doc.nodes[idx].tag == "choice" {
                let gc = guard_display(&block_text(doc, idx, "guard").unwrap_or_default());
                if gc.is_empty() {
                    (String::new(), PartStyle::Trig)
                } else {
                    (format!("[{}]", gc), PartStyle::TrigBrief)
                }
            } else {
                ("[else]".to_string(), PartStyle::Trig)
            };
            let (act, st) = act_for(idx, kind);
            vec![part(g, style), part(act, st)]
        }
    }
}

fn row_lead(kind: RowKind, has_choice: bool) -> f32 {
    match kind {
        RowKind::Initial => 14.0,
        RowKind::History => 18.0,
        RowKind::State => 14.0,
        RowKind::Branch => 14.0,
        RowKind::Tran if has_choice => 14.0,
        RowKind::Model | RowKind::Package | RowKind::Folder | RowKind::Class => 30.0,
        RowKind::Statechart => 20.0,
        RowKind::Attribute | RowKind::Operation | RowKind::File => 16.0,
        _ => 0.0,
    }
}

struct Ctx<'a> {
    doc: &'a Doc,
    folded: &'a HashSet<String>,
    keys: &'a HashMap<usize, String>,
    show_actions: bool,
    hide_code: bool,
}

fn push_row(
    ctx: &Ctx,
    rows: &mut Vec<Row>,
    kind: RowKind,
    idx: usize,
    depth: usize,
    tparent: Option<usize>,
    parent_row: Option<usize>,
    class: Option<usize>,
    orphan: bool,
    has_choice: bool,
    can_fold: bool,
) -> usize {
    let key = ctx.keys[&idx].clone();
    let is_folded = ctx.folded.contains(&key);
    let parts = make_parts(
        ctx.doc,
        kind,
        idx,
        is_folded,
        ctx.show_actions,
        ctx.hide_code,
    );
    let lead = row_lead(kind, has_choice);
    rows.push(Row {
        kind,
        node: idx,
        depth,
        orphan,
        has_choice,
        parent_row,
        tparent_row: tparent,
        class,
        folded: is_folded,
        can_fold,
        key,
        parts,
        internal: false,
        unresolved: false,
        lead,
    });
    rows.len() - 1
}

fn emit_tran(
    ctx: &Ctx,
    rows: &mut Vec<Row>,
    t: usize,
    d: usize,
    parent_row: Option<usize>,
    class: usize,
) {
    let tag = &ctx.doc.nodes[t].tag;
    let kind = if tag == "tran" {
        RowKind::Tran
    } else {
        RowKind::Branch
    };
    let has_choice = ctx.doc.nodes[t]
        .children
        .iter()
        .any(|&c| matches!(ctx.doc.nodes[c].tag.as_str(), "choice" | "else"));
    let key = ctx.keys[&t].clone();
    let r = push_row(
        ctx,
        rows,
        kind,
        t,
        d,
        None,
        parent_row,
        Some(class),
        false,
        has_choice,
        kind == RowKind::Tran && has_choice,
    );
    if has_choice && !ctx.folded.contains(&key) {
        let children: Vec<usize> = ctx.doc.nodes[t].children.clone();
        for b in children {
            if matches!(ctx.doc.nodes[b].tag.as_str(), "choice" | "else") {
                emit_tran(ctx, rows, b, d + 1, Some(r), class);
            }
        }
    }
}

fn emit_state(
    ctx: &Ctx,
    rows: &mut Vec<Row>,
    h: &Hierarchy,
    info: &ClassInfo,
    s: usize,
    d: usize,
    prow: Option<usize>,
    emitted: &mut HashSet<usize>,
) {
    if !emitted.insert(s) {
        return;
    }
    let kids_of_state = h
        .children_of
        .get(&s)
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    let can_fold = kids_of_state || !ctx.doc.nodes[s].children.is_empty();
    let r = push_row(
        ctx,
        rows,
        RowKind::State,
        s,
        d,
        prow,
        None,
        Some(info.node),
        h.orphans.contains(&s),
        false,
        can_fold,
    );
    let key = ctx.keys[&s].clone();
    if ctx.folded.contains(&key) {
        return;
    }
    for t in ["entry", "exit"] {
        for b in kids(ctx.doc, s, t) {
            let empty = ctx.doc.nodes[b]
                .lines
                .as_ref()
                .map(|ls| ls.iter().all(|l| l.trim().is_empty()))
                .unwrap_or(true);
            if empty {
                continue;
            }
            push_row(
                ctx,
                rows,
                if t == "entry" {
                    RowKind::Entry
                } else {
                    RowKind::Exit
                },
                b,
                d + 1,
                None,
                None,
                Some(info.node),
                false,
                false,
                false,
            );
        }
    }
    for i in kids(ctx.doc, s, "initial") {
        push_row(
            ctx,
            rows,
            RowKind::Initial,
            i,
            d + 1,
            None,
            None,
            Some(info.node),
            false,
            false,
            false,
        );
    }
    for x in kids(ctx.doc, s, "history") {
        push_row(
            ctx,
            rows,
            RowKind::History,
            x,
            d + 1,
            None,
            None,
            Some(info.node),
            false,
            false,
            false,
        );
    }
    for t in kids(ctx.doc, s, "tran") {
        emit_tran(ctx, rows, t, d + 1, None, info.node);
    }
    if let Some(cs) = h.children_of.get(&s) {
        let cs = cs.clone();
        for c in cs {
            emit_state(ctx, rows, h, info, c, d + 1, Some(r), emitted);
        }
    }
}

fn emit_machine(ctx: &Ctx, rows: &mut Vec<Row>, info: &ClassInfo, base: usize, sc_row: usize) {
    let h = build_hierarchy(ctx.doc, info);
    let Some(sc) = info.sc else { return };
    for i in kids(ctx.doc, sc, "initial") {
        push_row(
            ctx,
            rows,
            RowKind::Initial,
            i,
            base,
            None,
            None,
            Some(info.node),
            false,
            false,
            false,
        );
    }
    let mut emitted: HashSet<usize> = HashSet::new();
    for &s in &h.tops {
        emit_state(ctx, rows, &h, info, s, base, Some(sc_row), &mut emitted);
    }
}

fn compute_links(
    doc: &Doc,
    classes: &[ClassInfo],
    rows: &mut Vec<Row>,
    folded: &HashSet<String>,
    keys: &HashMap<usize, String>,
) -> (Vec<Link>, Vec<Net>, usize) {
    // --- links ---
    let mut state_row: HashMap<usize, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.kind == RowKind::State {
            state_row.insert(r.node, i);
        }
    }
    let mut links: Vec<Link> = Vec::new();
    for ri in 0..rows.len() {
        let kind = rows[ri].kind;
        let has_choice = rows[ri].has_choice;
        if !is_tran_row(kind) || has_choice {
            continue;
        }
        let node = rows[ri].node;
        let tg_owned = attr(doc, node, "target").map(|s| s.to_string());
        let Some(tg) = tg_owned else {
            rows[ri].internal = true;
            continue;
        };
        let Some(cls_node) = rows[ri].class else {
            rows[ri].unresolved = true;
            continue;
        };
        let Some(info) = classes.iter().find(|ci| ci.node == cls_node) else {
            rows[ri].unresolved = true;
            continue;
        };
        let Some(&st) = info.by_name.get(tg.as_str()) else {
            rows[ri].unresolved = true;
            continue;
        };
        let vis = visible_state(doc, folded, &keys, info, st);
        let Some(&tr) = state_row.get(&vis) else {
            rows[ri].unresolved = true;
            continue;
        };
        let via = attr(doc, node, "via") == Some("history");
        let hist = if via {
            kids(doc, st, "history").into_iter().next()
        } else {
            None
        };
        let hist_type = hist
            .and_then(|h| attr(doc, h, "type"))
            .map(|s| s.to_string());
        links.push(Link {
            row: ri,
            target_row: tr,
            target_name: tg,
            via_history: via,
            hist_type,
            lo: ri.min(tr),
            hi: ri.max(tr),
            lane: 0,
            net: 0,
        });
    }

    // --- shared lanes (nets) ---
    let mut nets: Vec<Net> = Vec::new();
    let mut net_idx: HashMap<(usize, bool), usize> = HashMap::new();
    for li in 0..links.len() {
        let key = (links[li].target_row, links[li].via_history);
        let lo = links[li].lo;
        let hi = links[li].hi;
        let ni = match net_idx.get(&key).copied() {
            Some(i) => i,
            None => {
                nets.push(Net {
                    members: Vec::new(),
                    lo,
                    hi,
                });
                let i = nets.len() - 1;
                net_idx.insert(key, i);
                i
            }
        };
        let net = &mut nets[ni];
        net.members.push(li);
        net.lo = net.lo.min(lo);
        net.hi = net.hi.max(hi);
        links[li].net = ni;
    }
    let mut order: Vec<usize> = (0..nets.len()).collect();
    order.sort_by_key(|&i| (nets[i].hi - nets[i].lo, nets[i].lo));
    let mut lanes: Vec<Vec<usize>> = Vec::new();
    for &ni in &order {
        let (nlo, nhi) = (nets[ni].lo, nets[ni].hi);
        let mut k: Option<usize> = None;
        for (lane_i, lane) in lanes.iter().enumerate() {
            if lane.iter().all(|&o| nhi < nets[o].lo || nlo > nets[o].hi) {
                k = Some(lane_i);
                break;
            }
        }
        let k = match k {
            Some(k) => k,
            None => {
                lanes.push(Vec::new());
                lanes.len() - 1
            }
        };
        lanes[k].push(ni);
        for &li in &nets[ni].members {
            links[li].lane = k;
        }
    }
    let lane_count = lanes.len();
    (links, nets, lane_count)
}

/// Scoped layout for a single class's `<statechart>`; used by SM floating windows.
pub fn layout_statechart(
    doc: &Doc,
    class_node: usize,
    statechart_node: usize,
    folded: &HashSet<String>,
    show_actions: bool,
    hide_code: bool,
) -> Layout {
    let keys = build_keys(doc);
    let classes = collect_classes(doc);
    let Some(info) = classes
        .iter()
        .find(|ci| ci.node == class_node && ci.sc == Some(statechart_node))
    else {
        return Layout::default();
    };
    let ctx = Ctx {
        doc,
        folded,
        keys: &keys,
        show_actions,
        hide_code,
    };
    let mut rows: Vec<Row> = Vec::new();
    let sc_can_fold = !doc.nodes[statechart_node].children.is_empty();
    let sr = push_row(
        &ctx,
        &mut rows,
        RowKind::Statechart,
        statechart_node,
        0,
        None,
        None,
        None,
        false,
        false,
        sc_can_fold,
    );
    let sc_key = keys[&statechart_node].clone();
    if !folded.contains(&sc_key) {
        emit_machine(&ctx, &mut rows, info, 1, sr);
    }
    let (links, nets, lane_count) = compute_links(doc, &classes, &mut rows, folded, &keys);
    Layout {
        rows,
        links,
        nets,
        lane_count,
    }
}

pub fn layout(doc: &Doc, folded: &HashSet<String>, show_actions: bool, hide_code: bool) -> Layout {
    let keys = build_keys(doc);
    let classes = collect_classes(doc);
    let mut rows: Vec<Row> = Vec::new();

    fn emit_class(
        ctx: &Ctx,
        rows: &mut Vec<Row>,
        classes: &[ClassInfo],
        c: usize,
        d: usize,
        tparent: Option<usize>,
    ) {
        let info = classes.iter().find(|ci| ci.node == c);
        let can_fold = !ctx.doc.nodes[c].children.is_empty();
        let r = push_row(
            ctx,
            rows,
            RowKind::Class,
            c,
            d,
            tparent,
            None,
            None,
            false,
            false,
            can_fold,
        );
        let key = ctx.keys[&c].clone();
        if ctx.folded.contains(&key) {
            return;
        }
        for &m in &ctx.doc.nodes[c].children.clone() {
            let tag = ctx.doc.nodes[m].tag.as_str();
            if tag == "attribute" || tag == "operation" {
                push_row(
                    ctx,
                    rows,
                    if tag == "attribute" {
                        RowKind::Attribute
                    } else {
                        RowKind::Operation
                    },
                    m,
                    d + 1,
                    Some(r),
                    None,
                    None,
                    false,
                    false,
                    false,
                );
            }
        }
        if let Some(info) = info {
            if let Some(sc) = info.sc {
                let sc_key = ctx.keys[&sc].clone();
                let sc_can_fold = !ctx.doc.nodes[sc].children.is_empty();
                let sr = push_row(
                    ctx,
                    rows,
                    RowKind::Statechart,
                    sc,
                    d + 1,
                    Some(r),
                    None,
                    None,
                    false,
                    false,
                    sc_can_fold,
                );
                if !ctx.folded.contains(&sc_key) {
                    emit_machine(ctx, rows, info, d + 2, sr);
                }
            }
        }
    }

    fn emit_pkg(
        ctx: &Ctx,
        rows: &mut Vec<Row>,
        classes: &[ClassInfo],
        p: usize,
        d: usize,
        tparent: Option<usize>,
    ) {
        let can_fold = !ctx.doc.nodes[p].children.is_empty();
        let r = push_row(
            ctx,
            rows,
            RowKind::Package,
            p,
            d,
            tparent,
            None,
            None,
            false,
            false,
            can_fold,
        );
        let key = ctx.keys[&p].clone();
        if ctx.folded.contains(&key) {
            return;
        }
        for &c in &ctx.doc.nodes[p].children.clone() {
            match ctx.doc.nodes[c].tag.as_str() {
                "attribute" | "operation" => {
                    push_row(
                        ctx,
                        rows,
                        if ctx.doc.nodes[c].tag == "attribute" {
                            RowKind::Attribute
                        } else {
                            RowKind::Operation
                        },
                        c,
                        d + 1,
                        Some(r),
                        None,
                        None,
                        false,
                        false,
                        false,
                    );
                }
                "class" => emit_class(ctx, rows, classes, c, d + 1, Some(r)),
                "package" => emit_pkg(ctx, rows, classes, c, d + 1, Some(r)),
                _ => {}
            }
        }
    }

    #[derive(Default)]
    struct DirInfo {
        marker: Option<usize>,
        children: Vec<FileChild>,
    }
    enum FileChild {
        Dir(String),
        File(usize),
    }
    fn ensure_dir(
        dirs: &mut HashMap<String, DirInfo>,
        roots: &mut Vec<FileChild>,
        path: &str,
    ) -> String {
        let mut cur = String::new();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            let parent_key = cur.clone();
            cur.push_str(seg);
            cur.push('/');
            if !dirs.contains_key(&cur) {
                dirs.insert(cur.clone(), DirInfo::default());
                if parent_key.is_empty() {
                    roots.push(FileChild::Dir(cur.clone()));
                } else if let Some(p) = dirs.get_mut(&parent_key) {
                    p.children.push(FileChild::Dir(cur.clone()));
                }
            }
        }
        cur
    }
    fn push_folder_row(
        ctx: &Ctx,
        rows: &mut Vec<Row>,
        key: String,
        node: usize,
        depth: usize,
        path: &str,
        can_fold: bool,
    ) -> usize {
        let folded = ctx.folded.contains(&key);
        let parts = vec![
            Part {
                text: path.to_string(),
                style: PartStyle::MatterName,
            },
            Part {
                text: "  folder".into(),
                style: PartStyle::MatterDetail,
            },
        ];
        rows.push(Row {
            kind: RowKind::Folder,
            node,
            depth,
            orphan: false,
            has_choice: false,
            parent_row: None,
            tparent_row: None,
            class: None,
            folded,
            can_fold,
            key,
            parts,
            internal: false,
            unresolved: false,
            lead: row_lead(RowKind::Folder, false),
        });
        rows.len() - 1
    }
    fn emit_dir(
        ctx: &Ctx,
        rows: &mut Vec<Row>,
        dirs: &HashMap<String, DirInfo>,
        path: &str,
        depth: usize,
    ) {
        let Some(info) = dirs.get(path) else { return };
        let key = match info.marker {
            Some(n) => ctx.keys[&n].clone(),
            None => format!("folder:{}", path),
        };
        let node = info.marker.unwrap_or(ctx.doc.root);
        let can_fold = !info.children.is_empty();
        let r = push_folder_row(ctx, rows, key.clone(), node, depth, path, can_fold);
        if ctx.folded.contains(&key) {
            return;
        }
        for ch in &info.children {
            match ch {
                FileChild::Dir(p) => emit_dir(ctx, rows, dirs, p, depth + 1),
                FileChild::File(n) => {
                    push_row(
                        ctx,
                        rows,
                        RowKind::File,
                        *n,
                        depth + 1,
                        None,
                        Some(r),
                        None,
                        false,
                        false,
                        false,
                    );
                }
            }
        }
    }

    let ctx = Ctx {
        doc,
        folded,
        keys: &keys,
        show_actions,
        hide_code,
    };
    let root_idx = doc.root;
    let root_key = keys[&root_idx].clone();
    let root_children = doc.nodes[root_idx].children.clone();
    let can_fold_root = !root_children.is_empty();
    push_row(
        &ctx,
        &mut rows,
        RowKind::Model,
        root_idx,
        0,
        None,
        None,
        None,
        false,
        false,
        can_fold_root,
    );
    if !folded.contains(&root_key) {
        // packages first (canonical order)
        for &c in &root_children {
            if doc.nodes[c].tag == "package" {
                emit_pkg(&ctx, &mut rows, &classes, c, 1, None);
            }
        }
        // file/folder hierarchy derived from <file path="..."> entries
        let mut dirs: HashMap<String, DirInfo> = HashMap::new();
        let mut file_roots: Vec<FileChild> = Vec::new();
        for &c in &root_children {
            if doc.nodes[c].tag != "file" {
                continue;
            }
            let raw = attr(doc, c, "path").unwrap_or("").trim().to_string();
            if raw.is_empty() {
                continue;
            }
            if raw.ends_with('/') {
                let dirpath = format!("{}/", raw.trim_end_matches('/'));
                ensure_dir(&mut dirs, &mut file_roots, &dirpath);
                if let Some(d) = dirs.get_mut(&dirpath) {
                    if d.marker.is_none() {
                        d.marker = Some(c);
                    }
                }
            } else {
                let (parent, name) = match raw.rfind('/') {
                    Some(i) => (&raw[..=i], &raw[i + 1..]),
                    None => ("", raw.as_str()),
                };
                if name.is_empty() {
                    continue;
                }
                if !parent.is_empty() {
                    ensure_dir(&mut dirs, &mut file_roots, parent);
                }
                if parent.is_empty() {
                    file_roots.push(FileChild::File(c));
                } else if let Some(d) = dirs.get_mut(parent) {
                    d.children.push(FileChild::File(c));
                }
            }
        }
        for ch in &file_roots {
            match ch {
                FileChild::Dir(p) => emit_dir(&ctx, &mut rows, &dirs, p, 1),
                FileChild::File(n) => {
                    push_row(
                        &ctx,
                        &mut rows,
                        RowKind::File,
                        *n,
                        1,
                        None,
                        None,
                        None,
                        false,
                        false,
                        false,
                    );
                }
            }
        }
    }

    let (links, nets, lane_count) = compute_links(doc, &classes, &mut rows, folded, &keys);
    // renumber link.net to the net's original index (already set)

    Layout {
        rows,
        links,
        nets,
        lane_count,
    }
}
