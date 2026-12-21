//! Built-in code generation (hard-coded in Rust, no external scripts).
//!
//! A model's <file path="..."><text>...</text></file> entries are templates.
//! Handwritten text is copied verbatim; the following directives expand
//! package objects in the currently selected target language:
//!
//!   $declare_sm${<package>::<Class>}   state machine declarations (descriptors + state functions)
//!   $define_sm${<package>::<Class>}    state machine definitions (descriptors + state functions)
//!   $declare_ao${<package>::<Class>}   class struct definition (typedef struct Class { ... } Class;)
//!   $define_ao${<package>::<Class>}    class struct definition (struct Class { ... };)
//!   $declare${<package>::<Class>}      legacy combined declaration (struct + state machine declarations)
//!   $define${<package>::<Class>}       legacy combined production (state machine definitions)
//!
//! Nested packages use "::" as separator, e.g. $declare_sm${Outer::Inner::Foo}.

use crate::xml::{self, Doc, attr, block_text, kids, trig_list};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    C,
    Rust,
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Language::C => "C",
            Language::Rust => "Rust",
        }
    }

    pub fn all() -> [Language; 2] {
        [Language::C, Language::Rust]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedFile {
    pub path: String,
    pub content: String,
}

pub fn generate_files(text: &str, lang: Language) -> Result<Vec<GeneratedFile>, String> {
    let doc = xml::parse(text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for f in kids(&doc, doc.root, "file") {
        let path = attr(&doc, f, "path").unwrap_or("").trim().to_string();
        if path.is_empty() {
            return Err("file entry with empty path".into());
        }
        if path.ends_with('/') {
            continue; // folder marker
        }
        let tmpl = block_text(&doc, f, "text").unwrap_or_default();
        let content =
            expand_directives(&doc, &tmpl, lang).map_err(|e| format!("{}: {}", path, e))?;
        out.push(GeneratedFile { path, content });
    }
    Ok(out)
}

fn find_class(doc: &Doc, reference: &str) -> Result<usize, String> {
    let parts: Vec<&str> = reference
        .split("::")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("empty object reference".into());
    }
    let cname = parts[parts.len() - 1];
    let want_pkg = &parts[..parts.len() - 1];
    fn walk(
        doc: &Doc,
        node: usize,
        path: &mut Vec<String>,
        want: &[&str],
        cname: &str,
        found: &mut Option<usize>,
    ) {
        if found.is_some() {
            return;
        }
        for &c in &doc.nodes[node].children {
            let tag = doc.nodes[c].tag.as_str();
            if tag == "class" {
                if attr(doc, c, "name") == Some(cname)
                    && path.len() == want.len()
                    && path.iter().zip(want.iter()).all(|(a, b)| a == b)
                {
                    *found = Some(c);
                    return;
                }
            } else if tag == "package" {
                let name = attr(doc, c, "name").unwrap_or("").to_string();
                path.push(name);
                walk(doc, c, path, want, cname, found);
                path.pop();
                if found.is_some() {
                    return;
                }
            }
        }
    }
    let mut found = None;
    let mut path = Vec::new();
    walk(doc, doc.root, &mut path, want_pkg, cname, &mut found);
    found.ok_or_else(|| format!("no class {}", reference))
}

#[derive(Clone, Copy)]
enum CDirective {
    Declare,
    Define,
    DeclareSm,
    DefineSm,
    DeclareAo,
    RemovedDefineAo,
}

fn expand_directives(doc: &Doc, tmpl: &str, lang: Language) -> Result<String, String> {
    const PREFIXES: [(&str, CDirective); 6] = [
        ("$declare_sm${", CDirective::DeclareSm),
        ("$define_sm${", CDirective::DefineSm),
        ("$declare_ao${", CDirective::DeclareAo),
        ("$define_ao${", CDirective::RemovedDefineAo),
        ("$declare${", CDirective::Declare),
        ("$define${", CDirective::Define),
    ];
    let mut out = String::new();
    let mut pos = 0usize;
    loop {
        let rest = &tmpl[pos..];
        let mut next: Option<(usize, &'static str, CDirective)> = None;
        for (prefix, kind) in PREFIXES {
            if let Some(i) = rest.find(prefix) {
                if next.map(|(ni, _, _)| i < ni).unwrap_or(true) {
                    next = Some((i, prefix, kind));
                }
            }
        }
        let Some((idx, prefix, kind)) = next else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..idx]);
        let after = &rest[idx + prefix.len()..];
        let Some(end) = after.find('}') else {
            return Err(format!("unterminated {}", prefix.trim_end_matches('{')));
        };
        let reference = after[..end].trim();
        let cls = find_class(doc, reference)?;
        let snippet = match lang {
            Language::C => match kind {
                CDirective::Declare => gen_c_decl(doc, cls)?,
                CDirective::Define => gen_c_def(doc, cls)?,
                CDirective::DeclareSm => gen_c_decl_sm(doc, cls)?,
                CDirective::DefineSm => gen_c_def(doc, cls)?,
                CDirective::DeclareAo => gen_c_decl_ao(doc, cls)?,
                CDirective::RemovedDefineAo => String::new(),
            },
            Language::Rust => match kind {
                CDirective::Declare => gen_rust_decl(doc, cls)?,
                CDirective::Define => gen_rust_def_sm(doc, cls)?,
                CDirective::DeclareSm => String::new(),
                CDirective::DefineSm => gen_rust_def_sm(doc, cls)?,
                CDirective::DeclareAo => gen_rust_decl_ao(doc, cls)?,
                CDirective::RemovedDefineAo => String::new(),
            },
        };
        out.push_str(snippet.trim_end_matches('\n'));
        pos += idx + prefix.len() + end + 1;
    }
    Ok(out)
}

struct ClassCtx {
    name: String,
    sc: Option<usize>,
    states: Vec<usize>,
    by_name: HashMap<String, usize>,
    ordered: Vec<usize>,
    children: HashMap<usize, Vec<usize>>,
}

fn build_ctx(doc: &Doc, cls: usize) -> Result<ClassCtx, String> {
    let name = attr(doc, cls, "name").unwrap_or("").to_string();
    if name.is_empty() {
        return Err("class with empty name".into());
    }
    let sc = kids(doc, cls, "statechart").into_iter().next();
    let states = sc.map(|m| kids(doc, m, "state")).unwrap_or_default();
    let mut by_name = HashMap::new();
    for &s in &states {
        if let Some(n) = attr(doc, s, "name") {
            by_name.insert(n.to_string(), s);
        }
    }
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut tops: Vec<usize> = Vec::new();
    for &s in &states {
        if let Some(sup) = attr(doc, s, "super").and_then(|n| by_name.get(n).copied()) {
            if sup != s {
                children.entry(sup).or_default().push(s);
            } else {
                tops.push(s);
            }
        } else {
            tops.push(s);
        }
    }
    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    fn visit(
        s: usize,
        children: &HashMap<usize, Vec<usize>>,
        seen: &mut HashSet<usize>,
        out: &mut Vec<usize>,
    ) {
        if !seen.insert(s) {
            return;
        }
        out.push(s);
        if let Some(cs) = children.get(&s) {
            for &c in cs {
                visit(c, children, seen, out);
            }
        }
    }
    for t in tops {
        visit(t, &children, &mut seen, &mut ordered);
    }
    for &s in &states {
        visit(s, &children, &mut seen, &mut ordered);
    }
    Ok(ClassCtx {
        name,
        sc,
        states,
        by_name,
        ordered,
        children,
    })
}

fn c_sig_name(sig: &str) -> String {
    if sig.ends_with("_SIG") {
        sig.to_string()
    } else {
        format!("{}_SIG", sig)
    }
}

fn state_name(doc: &Doc, s: usize) -> String {
    attr(doc, s, "name").unwrap_or("").to_string()
}

fn state_has_block(doc: &Doc, s: usize, tag: &str) -> bool {
    block_text(doc, s, tag)
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false)
}

fn c_struct_members(doc: &Doc, ctx: &ClassCtx, cls: usize) -> Vec<String> {
    // SM_Hsm member stays at offset 0 so the sm_hsm return macros
    // (_SM_TRAN / _SM_HIST cast their argument to SM_Hsm *) work with the
    // container pointer defined by the user prologue.
    let mut hsm_members: Vec<String> = Vec::new();
    let mut members: Vec<String> = Vec::new();
    for &c in &doc.nodes[cls].children {
        if doc.nodes[c].tag == "attribute" {
            let an = attr(doc, c, "name").unwrap_or("");
            let ty = attr(doc, c, "type").unwrap_or("int");
            if !an.is_empty() {
                let line = format!("    {} {};", ty, an);
                if ty.trim() == "SM_Hsm" {
                    hsm_members.push(line);
                } else {
                    members.push(line);
                }
            }
        }
    }
    let mut ordered = hsm_members;
    ordered.append(&mut members);
    let mut members = ordered;
    for &s in &ctx.ordered {
        if !kids(doc, s, "history").is_empty() {
            members.push(format!("    SM_StatePtr hist_{};", state_name(doc, s)));
        }
    }
    members
}

fn c_evt_type(doc: &Doc, sc: Option<usize>, class_name: &str) -> String {
    match sc
        .and_then(|sc| attr(doc, sc, "evt"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(v) => v.to_string(),
        None => format!("{}Evt", class_name),
    }
}

fn gen_c_decl_ao(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let mut out = format!("typedef struct {} {{\n", name);
    for m in c_struct_members(doc, &ctx, cls) {
        out.push_str(&m);
        out.push('\n');
    }
    out.push_str(&format!("}} {};\n", name));
    Ok(out)
}

fn gen_c_decl_sm(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let sc = ctx
        .sc
        .ok_or_else(|| format!("class {} has no statechart", name))?;
    let evt = c_evt_type(doc, Some(sc), name);
    let has_init = |s: usize| !kids(doc, s, "initial").is_empty();
    let has_entry = |s: usize| state_has_block(doc, s, "entry");
    let has_hist = |s: usize| !kids(doc, s, "history").is_empty();
    let has_exit = |s: usize| state_has_block(doc, s, "exit") || has_hist(s);

    let mut out = String::new();
    for &s in &ctx.ordered {
        let sn = state_name(doc, s);
        out.push_str(&format!("static SM_HsmState SM_HSM_ROM {}_{};\n", name, sn));
    }
    out.push('\n');
    out.push_str(&format!(
        "static SM_StatePtr {}_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT;\n",
        name
    ));
    for &s in &ctx.ordered {
        let sn = state_name(doc, s);
        if has_init(s) {
            out.push_str(&format!(
                "static SM_StatePtr {}_{}_init_(SM_Hsm * const hsm) SM_HSM_RETT;\n",
                name, sn
            ));
        }
        if has_entry(s) {
            out.push_str(&format!(
                "static void {}_{}_entry_(SM_Hsm * const hsm) SM_HSM_RETT;\n",
                name, sn
            ));
        }
        if has_exit(s) {
            out.push_str(&format!(
                "static void {}_{}_exit_(SM_Hsm * const hsm) SM_HSM_RETT;\n",
                name, sn
            ));
        }
        out.push_str(&format!(
            "static SM_RetState {}_{}_(SM_Hsm * const hsm, {} const * const e) SM_HSM_RETT;\n",
            name, sn, evt
        ));
    }
    Ok(out)
}

fn gen_c_decl(doc: &Doc, cls: usize) -> Result<String, String> {
    let mut out = gen_c_decl_ao(doc, cls)?;
    out.push('\n');
    out.push_str(&gen_c_decl_sm(doc, cls)?);
    Ok(out)
}

fn push_code(out: &mut String, code: &str, indent: &str) {
    for line in code.lines() {
        if line.trim().is_empty() {
            out.push('\n');
        } else {
            out.push_str(indent);
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
}

fn push_guard(out: &mut String, head: &str, guard: &str, indent: &str) {
    out.push_str(&format!("{}{} (\n", indent, head));
    for line in guard.lines() {
        if line.trim().is_empty() {
            out.push('\n');
        } else {
            out.push_str(indent);
            out.push_str("    ");
            out.push_str(line.trim());
            out.push('\n');
        }
    }
    out.push_str(&format!("{}) {{\n", indent));
}

fn push_return_target(
    out: &mut String,
    ctx: &ClassCtx,
    target: Option<&str>,
    via: Option<&str>,
    indent: &str,
) {
    match target {
        None => out.push_str(&format!("{}return _SM_HANDLED();\n", indent)),
        Some(t) => {
            if via == Some("history") {
                out.push_str(&format!("{}return _SM_HIST(me->hist_{});\n", indent, t));
            } else {
                out.push_str(&format!(
                    "{}return _SM_TRAN(&{}_{});\n",
                    indent, ctx.name, t
                ));
            }
        }
    }
}

fn emit_branch_chain(out: &mut String, doc: &Doc, ctx: &ClassCtx, node: usize, indent: &str) {
    let branches: Vec<usize> = doc.nodes[node]
        .children
        .iter()
        .copied()
        .filter(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"))
        .collect();
    if branches.is_empty() {
        return;
    }
    let has_else = branches.iter().any(|&b| doc.nodes[b].tag == "else");
    let mut first = true;
    for b in branches {
        let is_else = doc.nodes[b].tag == "else";
        if is_else {
            if first {
                out.push_str(&format!("{}else {{\n", indent));
            } else {
                out.push_str(&format!("{}}} else {{\n", indent));
            }
        } else {
            let guard = block_text(doc, b, "guard").unwrap_or_default();
            if first {
                push_guard(out, "if", &guard, indent);
            } else {
                out.push_str(&format!("{}}} else if (\n", indent));
                for line in guard.lines() {
                    if line.trim().is_empty() {
                        out.push('\n');
                    } else {
                        out.push_str(indent);
                        out.push_str("    ");
                        out.push_str(line.trim());
                        out.push('\n');
                    }
                }
                out.push_str(&format!("{}) {{\n", indent));
            }
        }
        first = false;
        let body_indent = format!("{}    ", indent);
        if let Some(act) = block_text(doc, b, "action") {
            push_code(out, &act, &body_indent);
        }
        let nested = doc.nodes[b]
            .children
            .iter()
            .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
        if nested {
            emit_branch_chain(out, doc, ctx, b, &body_indent);
        } else {
            let t = attr(doc, b, "target");
            let via = attr(doc, b, "via");
            push_return_target(out, ctx, t, via, &body_indent);
        }
    }
    out.push_str(&format!("{}}}\n", indent));
    if !has_else {
        out.push_str(&format!("{}return _SM_SUPER();\n", indent));
    }
}

fn emit_tran(out: &mut String, doc: &Doc, ctx: &ClassCtx, t: usize, indent: &str) {
    if let Some(act) = block_text(doc, t, "action") {
        push_code(out, &act, indent);
    }
    let has_branches = doc.nodes[t]
        .children
        .iter()
        .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
    if has_branches {
        emit_branch_chain(out, doc, ctx, t, indent);
    } else {
        let tgt = attr(doc, t, "target");
        let via = attr(doc, t, "via");
        push_return_target(out, ctx, tgt, via, indent);
    }
}

fn push_prologue(out: &mut String, doc: &Doc, node: usize, indent: &str) {
    if let Some(p) = block_text(doc, node, "prologue") {
        if !p.trim().is_empty() {
            push_code(out, &p, indent);
        }
    }
}

fn gen_c_def(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let sc = ctx
        .sc
        .ok_or_else(|| format!("class {} has no statechart", name))?;
    let evt = c_evt_type(doc, Some(sc), name);
    let top_initial = kids(doc, sc, "initial")
        .into_iter()
        .next()
        .ok_or_else(|| format!("class {} has no top-level initial transition", name))?;
    let top_target = attr(doc, top_initial, "target")
        .ok_or_else(|| format!("class {} top-level initial has no target", name))?
        .to_string();
    if !ctx.by_name.contains_key(&top_target) {
        return Err(format!("unknown initial target {}", top_target));
    }

    let has_init = |s: usize| !kids(doc, s, "initial").is_empty();
    let has_entry = |s: usize| state_has_block(doc, s, "entry");
    let has_hist = |s: usize| !kids(doc, s, "history").is_empty();
    let has_exit = |s: usize| state_has_block(doc, s, "exit") || has_hist(s);

    let mut out = String::new();
    for &s in &ctx.ordered {
        let sn = state_name(doc, s);
        let sup = attr(doc, s, "super")
            .map(|p| format!("(SM_StatePtr)&{}_{}", name, p))
            .unwrap_or_else(|| "SM_HSM_TOP".to_string());
        let init = if has_init(s) {
            format!("(SM_InitHandler)&{}_{}_init_", name, sn)
        } else {
            "(SM_InitHandler)0".to_string()
        };
        let entry = if has_entry(s) {
            format!("(SM_ActionHandler)&{}_{}_entry_", name, sn)
        } else {
            "(SM_ActionHandler)0".to_string()
        };
        let exit = if has_exit(s) {
            format!("(SM_ActionHandler)&{}_{}_exit_", name, sn)
        } else {
            "(SM_ActionHandler)0".to_string()
        };
        out.push_str(&format!(
            "static SM_HsmState SM_HSM_ROM {}_{} = {{\n",
            name, sn
        ));
        out.push_str(&format!("    {}, // super\n", sup));
        out.push_str(&format!("    {}, // init_\n", init));
        out.push_str(&format!("    {}, // entry_\n", entry));
        out.push_str(&format!("    {}, // exit_\n", exit));
        out.push_str(&format!(
            "    (SM_StateHandler)&{}_{}_ // handler\n",
            name, sn
        ));
        out.push_str("};\n");
    }
    out.push('\n');

    let hist_states: Vec<usize> = ctx
        .states
        .iter()
        .copied()
        .filter(|&s| has_hist(s))
        .collect();
    out.push_str(&format!(
        "static SM_StatePtr {}_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT {{\n",
        name
    ));
    if let Some(act) = block_text(doc, top_initial, "action") {
        push_code(&mut out, &act, "    ");
    }
    if !hist_states.is_empty() {
        for s in hist_states {
            let sn = state_name(doc, s);
            let h = kids(doc, s, "history")[0];
            let target = attr(doc, h, "target")
                .map(String::from)
                .or_else(|| {
                    kids(doc, s, "initial")
                        .first()
                        .and_then(|&i| attr(doc, i, "target"))
                        .map(String::from)
                })
                .or_else(|| {
                    ctx.children
                        .get(&s)
                        .and_then(|v| v.first())
                        .map(|&c| state_name(doc, c))
                })
                .unwrap_or_else(|| sn.clone());
            out.push_str(&format!("    me->hist_{} = &{}_{};\n", sn, name, target));
        }
    }
    out.push_str(&format!(
        "    return _SM_INIT(&{}_{});\n}}\n\n",
        name, top_target
    ));

    for &s in &ctx.ordered {
        let sn = state_name(doc, s);
        if let Some(init) = kids(doc, s, "initial").into_iter().next() {
            let target = attr(doc, init, "target").unwrap_or("");
            let init_act = block_text(doc, init, "action").unwrap_or_default();
            out.push_str(&format!(
                "static SM_StatePtr {}_{}_init_(SM_Hsm * const hsm) SM_HSM_RETT {{\n",
                name, sn
            ));
            if !init_act.trim().is_empty() {
                push_prologue(&mut out, doc, s, "    ");
                push_code(&mut out, &init_act, "    ");
            }
            out.push_str(&format!("    return _SM_INIT(&{}_{});\n}}\n", name, target));
        }
        if has_entry(s) {
            out.push_str(&format!(
                "static void {}_{}_entry_(SM_Hsm * const hsm) SM_HSM_RETT {{\n",
                name, sn
            ));
            push_prologue(&mut out, doc, s, "    ");
            if let Some(act) = block_text(doc, s, "entry") {
                push_code(&mut out, &act, "    ");
            }
            out.push_str("}\n");
        }
        if has_exit(s) {
            out.push_str(&format!(
                "static void {}_{}_exit_(SM_Hsm * const hsm) SM_HSM_RETT {{\n",
                name, sn
            ));
            push_prologue(&mut out, doc, s, "    ");
            if let Some(act) = block_text(doc, s, "exit") {
                push_code(&mut out, &act, "    ");
            }
            if let Some(h) = kids(doc, s, "history").into_iter().next() {
                let ht = attr(doc, h, "type").unwrap_or("shallow");
                if ht == "deep" {
                    out.push_str(&format!("    me->hist_{} = hsm->curr;\n", sn));
                } else {
                    out.push_str(&format!(
                        "    me->hist_{} = SM_Hsm_childState_(hsm, &{}_{});\n",
                        sn, name, sn
                    ));
                }
            }
            out.push_str("}\n");
        }

        out.push_str(&format!(
            "static SM_RetState {}_{}_(SM_Hsm * const hsm, {} const * const e) SM_HSM_RETT {{\n",
            name, sn, evt
        ));
        push_prologue(&mut out, doc, s, "    ");
        out.push_str("    switch (e->sig) {\n");
        let mut catchalls: Vec<usize> = Vec::new();
        for t in kids(doc, s, "tran") {
            let trig = attr(doc, t, "trig").unwrap_or("");
            let sigs: Vec<&str> = trig_list(trig)
                .into_iter()
                .map(|x| x.trim())
                .filter(|x| !x.is_empty())
                .collect();
            if sigs.contains(&xml::CATCH_ALL) {
                catchalls.push(t);
                continue;
            }
            if sigs.is_empty() {
                continue;
            }
            for sig in &sigs {
                out.push_str(&format!("        case {}:\n", c_sig_name(sig)));
            }
            out.push_str("        {\n");
            emit_tran(&mut out, doc, &ctx, t, "            ");
            out.push_str("        }\n");
        }
        out.push_str("        default: {\n");
        if catchalls.is_empty() {
            out.push_str("            return _SM_SUPER();\n");
        } else {
            for t in catchalls {
                emit_tran(&mut out, doc, &ctx, t, "            ");
            }
        }
        out.push_str("        }\n    }\n}\n\n");
    }
    Ok(out)
}

// ------------------------------------------------------------------ Rust --

fn rust_evt_type(doc: &Doc, sc: Option<usize>, class_name: &str) -> String {
    match sc
        .and_then(|sc| attr(doc, sc, "evt"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(v) => v.to_string(),
        None => format!("{}Evt", class_name),
    }
}

fn gen_rust_decl_ao(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let cname = name;
    let mut out = format!("pub struct {} {{\n", cname);
    for &c in &doc.nodes[cls].children {
        if doc.nodes[c].tag == "attribute" {
            let an = attr(doc, c, "name").unwrap_or("");
            let ty = attr(doc, c, "type").unwrap_or("");
            if !an.is_empty() && ty.trim() != "SM_Hsm" {
                out.push_str(&format!("    {}: {},\n", an, ty));
            }
        }
    }
    for &s in &ctx.ordered {
        if !kids(doc, s, "history").is_empty() {
            out.push_str(&format!(
                "    hist_{}: Option<StateRef<{}>>,\n",
                state_name(doc, s),
                cname
            ));
        }
    }
    out.push_str("}\n");
    Ok(out)
}

fn rust_ret_expr(ctx: &ClassCtx, target: Option<&str>, via: Option<&str>) -> String {
    match target {
        None => "HsmStateRet::SM_HANDLED".to_string(),
        Some(t) => {
            if via == Some("history") {
                format!("HsmStateRet::SM_HISTORY(me.hist_{}.unwrap())", t)
            } else {
                format!("HsmStateRet::SM_TRANSITION(&{}_{})", ctx.name, t)
            }
        }
    }
}

fn push_rust_guard(out: &mut String, head: &str, guard: &str, indent: &str) {
    let lines: Vec<&str> = guard
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() == 1 {
        out.push_str(&format!("{}{} {} {{\n", indent, head, lines[0]));
    } else {
        out.push_str(&format!("{}{} (\n", indent, head));
        for l in lines {
            out.push_str(&format!("{}    {}\n", indent, l));
        }
        out.push_str(&format!("{}) {{\n", indent));
    }
}

fn emit_rust_branch_chain(out: &mut String, doc: &Doc, ctx: &ClassCtx, node: usize, indent: &str) {
    let branches: Vec<usize> = doc.nodes[node]
        .children
        .iter()
        .copied()
        .filter(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"))
        .collect();
    if branches.is_empty() {
        return;
    }
    let has_else = branches.iter().any(|&b| doc.nodes[b].tag == "else");
    let mut first = true;
    for b in branches {
        let is_else = doc.nodes[b].tag == "else";
        if is_else {
            if first {
                out.push_str(&format!("{}else {{\n", indent));
            } else {
                out.push_str(&format!("{}}} else {{\n", indent));
            }
        } else {
            let guard = block_text(doc, b, "guard").unwrap_or_default();
            let head = if first { "if" } else { "} else if" };
            push_rust_guard(out, head, &guard, indent);
        }
        first = false;
        let body_indent = format!("{}    ", indent);
        if let Some(act) = block_text(doc, b, "action") {
            push_code(out, &act, &body_indent);
        }
        let nested = doc.nodes[b]
            .children
            .iter()
            .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
        if nested {
            emit_rust_branch_chain(out, doc, ctx, b, &body_indent);
        } else {
            let t = attr(doc, b, "target");
            let via = attr(doc, b, "via");
            out.push_str(&format!(
                "{}return {};\n",
                body_indent,
                rust_ret_expr(ctx, t, via)
            ));
        }
    }
    out.push_str(&format!("{}}}\n", indent));
    if !has_else {
        out.push_str(&format!("{}return HsmStateRet::SM_SUPER;\n", indent));
    }
}

fn emit_rust_tran(out: &mut String, doc: &Doc, ctx: &ClassCtx, t: usize, indent: &str) {
    if let Some(act) = block_text(doc, t, "action") {
        push_code(out, &act, indent);
    }
    let has_branches = doc.nodes[t]
        .children
        .iter()
        .any(|&c| matches!(doc.nodes[c].tag.as_str(), "choice" | "else"));
    if has_branches {
        emit_rust_branch_chain(out, doc, ctx, t, indent);
    } else {
        let tgt = attr(doc, t, "target");
        let via = attr(doc, t, "via");
        out.push_str(&format!("{}{}\n", indent, rust_ret_expr(ctx, tgt, via)));
    }
}

fn gen_rust_def_sm(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let cname = name;
    let sc = ctx
        .sc
        .ok_or_else(|| format!("class {} has no statechart", name))?;
    let evt = rust_evt_type(doc, Some(sc), name);
    let top_initial = kids(doc, sc, "initial")
        .into_iter()
        .next()
        .ok_or_else(|| format!("class {} has no top-level initial transition", name))?;
    let top_target = attr(doc, top_initial, "target")
        .ok_or_else(|| format!("class {} top-level initial has no target", name))?
        .to_string();
    if !ctx.by_name.contains_key(&top_target) {
        return Err(format!("unknown initial target {}", top_target));
    }

    let has_init = |s: usize| !kids(doc, s, "initial").is_empty();
    let has_entry = |s: usize| state_has_block(doc, s, "entry");
    let has_hist = |s: usize| !kids(doc, s, "history").is_empty();
    let has_exit = |s: usize| state_has_block(doc, s, "exit") || has_hist(s);

    let mut out = String::new();
    out.push_str(&format!(
        "impl HsmTrait for {} {{\n    type Event = {};\n\n    fn top_initial(me: &mut Self) -> StateRef<Self> {{\n",
        cname, evt
    ));
    if let Some(act) = block_text(doc, top_initial, "action") {
        push_code(&mut out, &act, "        ");
    }
    for s in ctx.states.iter().copied().filter(|&s| has_hist(s)) {
        let sn = state_name(doc, s);
        let h = kids(doc, s, "history")[0];
        let target = attr(doc, h, "target")
            .map(String::from)
            .or_else(|| {
                kids(doc, s, "initial")
                    .first()
                    .and_then(|&i| attr(doc, i, "target"))
                    .map(String::from)
            })
            .or_else(|| {
                ctx.children
                    .get(&s)
                    .and_then(|v| v.first())
                    .map(|&c| state_name(doc, c))
            })
            .unwrap_or_else(|| sn.clone());
        out.push_str(&format!(
            "        me.hist_{} = Some(&{}_{});\n",
            sn, name, target
        ));
    }
    out.push_str(&format!("        &{}_{}\n    }}\n}}\n\n", name, top_target));

    for &s in &ctx.ordered {
        let sn = state_name(doc, s);
        let parent = attr(doc, s, "super")
            .map(|p| format!("Some(&{}_{})", name, p))
            .unwrap_or_else(|| "SM_HSM_TOP".to_string());
        let init = if has_init(s) {
            format!("Some({}_{}_init_)", name, sn)
        } else {
            "None".to_string()
        };
        let entry = if has_entry(s) {
            format!("Some({}_{}_entry_)", name, sn)
        } else {
            "None".to_string()
        };
        let exit = if has_exit(s) {
            format!("Some({}_{}_exit_)", name, sn)
        } else {
            "None".to_string()
        };
        out.push_str(&format!(
            "static {}_{}: SM_State<{}> = SM_State {{\n    parent: {},\n    init: {},\n    entry: {},\n    exit: {},\n    handler: {}_{}_,\n}};\n\n",
            name, sn, cname, parent, init, entry, exit, name, sn
        ));
    }

    for &s in &ctx.ordered {
        let sn = state_name(doc, s);
        if let Some(init) = kids(doc, s, "initial").into_iter().next() {
            let target = attr(doc, init, "target").unwrap_or("");
            out.push_str(&format!(
                "fn {}_{}_init_(me: &mut {}) -> StateRef<{}> {{\n",
                name, sn, cname, cname
            ));
            push_prologue(&mut out, doc, s, "    ");
            if let Some(act) = block_text(doc, init, "action") {
                push_code(&mut out, &act, "    ");
            }
            out.push_str(&format!("    &{}_{}\n}}\n\n", name, target));
        }
        if has_entry(s) {
            out.push_str(&format!(
                "fn {}_{}_entry_(me: &mut {}) {{\n",
                name, sn, cname
            ));
            push_prologue(&mut out, doc, s, "    ");
            if let Some(act) = block_text(doc, s, "entry") {
                push_code(&mut out, &act, "    ");
            }
            out.push_str("}\n\n");
        }
        let hist = kids(doc, s, "history").into_iter().next();
        if has_exit(s) {
            let cur = if hist.is_some() { "curr" } else { "_curr" };
            out.push_str(&format!(
                "fn {}_{}_exit_(me: &mut {}, {}: StateRef<{}>) {{\n",
                name, sn, cname, cur, cname
            ));
            push_prologue(&mut out, doc, s, "    ");
            if let Some(act) = block_text(doc, s, "exit") {
                push_code(&mut out, &act, "    ");
            }
            if let Some(h) = hist {
                let ht = attr(doc, h, "type").unwrap_or("shallow");
                if ht == "deep" {
                    out.push_str(&format!("    me.hist_{} = Some(curr);\n", sn));
                } else {
                    out.push_str(&format!(
                        "    me.hist_{} = Some(child_state(curr, &{}_{}));\n",
                        sn, name, sn
                    ));
                }
            }
            out.push_str("}\n\n");
        }

        out.push_str(&format!(
            "fn {}_{}_(me: &mut {}, event: &{}) -> HsmStateRet<{}> {{\n",
            name, sn, cname, evt, cname
        ));
        push_prologue(&mut out, doc, s, "    ");
        out.push_str("    match event {\n");
        let mut catchalls: Vec<usize> = Vec::new();
        for t in kids(doc, s, "tran") {
            let trig = attr(doc, t, "trig").unwrap_or("");
            let sigs: Vec<&str> = trig_list(trig)
                .into_iter()
                .map(|x| x.trim())
                .filter(|x| !x.is_empty())
                .collect();
            if sigs.contains(&xml::CATCH_ALL) {
                catchalls.push(t);
                continue;
            }
            if sigs.is_empty() {
                continue;
            }
            let pat: Vec<String> = sigs
                .iter()
                .map(|sig| format!("{}::{}", evt, c_sig_name(sig)))
                .collect();
            out.push_str(&format!("        {} => {{\n", pat.join(" | ")));
            emit_rust_tran(&mut out, doc, &ctx, t, "            ");
            out.push_str("        }\n");
        }
        if catchalls.is_empty() {
            out.push_str("        _ => HsmStateRet::SM_SUPER,\n");
        } else {
            for t in catchalls {
                out.push_str("        _ => {\n");
                emit_rust_tran(&mut out, doc, &ctx, t, "            ");
                out.push_str("        }\n");
            }
        }
        out.push_str("    }\n}\n\n");
    }
    Ok(out)
}

fn gen_rust_decl(doc: &Doc, cls: usize) -> Result<String, String> {
    gen_rust_decl_ao(doc, cls)
}
