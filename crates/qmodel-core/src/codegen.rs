//! Built-in code generation (hard-coded in Rust, no external scripts).
//!
//! A model's <file path="..."><text>...</text></file> entries are templates.
//! Handwritten text is copied verbatim; the following directives expand
//! package objects in the currently selected target language:
//!
//!   $declare_sm${<package>::<Class>}   state machine declarations (descriptors + state functions)
//!   $define_sm${<package>::<Class>}    state machine definitions (descriptors + state functions)
//!   $declare_class${<package>::<Class>}   class struct and class operation declarations
//!   $define_class${<package>::<Class>}    class operation definitions
//!   $declare${<package>::<Object>}     generic declaration (class, package attribute, package operation)
//!   $define${<package>::<Object>}      generic definition (class, package attribute, package operation)
//!
//! Nested packages use "::" as separator, e.g. $declare_sm${Outer::Inner::Foo}.

use crate::xml::{self, attr, block_text, kids, trig_list, Doc};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectKind {
    Class,
    Attribute,
    Operation,
}

impl ObjectKind {
    fn label(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Attribute => "package attribute",
            Self::Operation => "package operation",
        }
    }
}

struct ObjectRef {
    node: usize,
    kind: ObjectKind,
}

fn object_kind(tag: &str) -> Option<ObjectKind> {
    match tag {
        "class" => Some(ObjectKind::Class),
        "attribute" => Some(ObjectKind::Attribute),
        "operation" => Some(ObjectKind::Operation),
        _ => None,
    }
}

fn package_path_exists(doc: &Doc, parts: &[&str]) -> bool {
    let mut node = doc.root;
    for &part in parts {
        let Some(next) = doc.nodes[node]
            .children
            .iter()
            .copied()
            .find(|&c| doc.nodes[c].tag == "package" && attr(doc, c, "name") == Some(part))
        else {
            return false;
        };
        node = next;
    }
    true
}

fn find_object(doc: &Doc, reference: &str) -> Result<ObjectRef, String> {
    let parts: Vec<&str> = reference
        .split("::")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("empty object reference".into());
    }
    let leaf = parts[parts.len() - 1];
    let want_pkg = &parts[..parts.len() - 1];
    let mut found = Vec::new();

    fn walk(
        doc: &Doc,
        node: usize,
        path: &mut Vec<String>,
        want: &[&str],
        leaf: &str,
        found: &mut Vec<ObjectRef>,
    ) {
        if path.len() == want.len() && path.iter().zip(want.iter()).all(|(a, b)| a == b) {
            for &c in &doc.nodes[node].children {
                let Some(kind) = object_kind(doc.nodes[c].tag.as_str()) else {
                    continue;
                };
                if attr(doc, c, "name") == Some(leaf) {
                    found.push(ObjectRef { node: c, kind });
                }
            }
        }
        for &c in &doc.nodes[node].children {
            if doc.nodes[c].tag == "package" {
                let name = attr(doc, c, "name").unwrap_or("").to_string();
                path.push(name);
                walk(doc, c, path, want, leaf, found);
                path.pop();
            }
        }
    }

    walk(doc, doc.root, &mut Vec::new(), want_pkg, leaf, &mut found);
    match found.len() {
        0 => {
            if package_path_exists(doc, &parts) {
                Err(format!(
                    "package {} cannot be declared or defined directly; reference a class, package attribute, or package operation",
                    reference
                ))
            } else {
                Err(format!("no object {}", reference))
            }
        }
        1 => Ok(found.remove(0)),
        n => Err(format!(
            "ambiguous object reference {} ({} matches)",
            reference, n
        )),
    }
}

fn require_class(object: &ObjectRef, reference: &str) -> Result<usize, String> {
    if object.kind == ObjectKind::Class {
        Ok(object.node)
    } else {
        Err(format!(
            "{} is a {}, not a class",
            reference,
            object.kind.label()
        ))
    }
}

#[derive(Clone, Copy)]
enum CDirective {
    Declare,
    Define,
    DeclareSm,
    DefineSm,
    DeclareClass,
    DefineClass,
}

const DIRECTIVE_BANNER_WIDTH: usize = 78;

fn directive_banner(fill: char, prefix: &str, reference: &str) -> String {
    let label = format!("{}{}}}", prefix, reference);
    let comment = "// ";
    let content_width = DIRECTIVE_BANNER_WIDTH - comment.len();
    let label_width = label.chars().count();
    if label_width + 2 > content_width {
        return format!("{comment}{label}");
    }
    let padding = content_width - label_width - 2;
    let left = padding / 2;
    let right = padding - left;
    format!(
        "{comment}{} {label} {}",
        fill.to_string().repeat(left),
        fill.to_string().repeat(right)
    )
}

fn expand_directives(doc: &Doc, tmpl: &str, lang: Language) -> Result<String, String> {
    for removed in ["$declare_ao${", "$define_ao${"] {
        if tmpl.contains(removed) {
            let replacement = removed.replace("_ao", "_class");
            return Err(format!(
                "unsupported directive {}; use {}",
                removed.trim_end_matches('{'),
                replacement.trim_end_matches('{')
            ));
        }
    }
    const PREFIXES: [(&str, CDirective); 6] = [
        ("$declare_sm${", CDirective::DeclareSm),
        ("$define_sm${", CDirective::DefineSm),
        ("$declare_class${", CDirective::DeclareClass),
        ("$define_class${", CDirective::DefineClass),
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
        let object = find_object(doc, reference)?;
        let snippet = match kind {
            CDirective::Declare => match (lang, object.kind) {
                (Language::C, ObjectKind::Class) => gen_c_decl(doc, object.node)?,
                (Language::Rust, ObjectKind::Class) => gen_rust_decl(doc, object.node)?,
                (Language::C, ObjectKind::Attribute) => {
                    gen_c_package_attribute(doc, object.node, reference, true)?
                }
                (Language::C, ObjectKind::Operation) => {
                    gen_c_package_operation(doc, object.node, reference, true)?
                }
                (Language::Rust, ObjectKind::Attribute | ObjectKind::Operation) => String::new(),
            },
            CDirective::Define => match (lang, object.kind) {
                (Language::C, ObjectKind::Class) => gen_c_def(doc, object.node)?,
                (Language::Rust, ObjectKind::Class) => gen_rust_def(doc, object.node)?,
                (Language::C, ObjectKind::Attribute) => {
                    gen_c_package_attribute(doc, object.node, reference, false)?
                }
                (Language::Rust, ObjectKind::Attribute) => {
                    gen_rust_package_attribute(doc, object.node, reference)?
                }
                (Language::C, ObjectKind::Operation) => {
                    gen_c_package_operation(doc, object.node, reference, false)?
                }
                (Language::Rust, ObjectKind::Operation) => {
                    gen_rust_package_operation(doc, object.node, reference)?
                }
            },
            CDirective::DeclareSm => {
                let cls = require_class(&object, reference)?;
                match lang {
                    Language::C => gen_c_decl_sm(doc, cls)?,
                    Language::Rust => String::new(),
                }
            }
            CDirective::DefineSm => {
                let cls = require_class(&object, reference)?;
                match lang {
                    Language::C => gen_c_def_sm(doc, cls)?,
                    Language::Rust => gen_rust_def_sm(doc, cls)?,
                }
            }
            CDirective::DeclareClass => {
                let cls = require_class(&object, reference)?;
                match lang {
                    Language::C => gen_c_decl_class(doc, cls)?,
                    Language::Rust => gen_rust_decl_class(doc, cls)?,
                }
            }
            CDirective::DefineClass => {
                let cls = require_class(&object, reference)?;
                match lang {
                    Language::C => gen_c_def_class(doc, cls)?,
                    Language::Rust => gen_rust_def_class(doc, cls)?,
                }
            }
        };
        let snippet = snippet.trim_end_matches('\n');
        if !snippet.is_empty() {
            out.push_str(&directive_banner('v', prefix, reference));
            out.push('\n');
            out.push_str(snippet);
            out.push('\n');
            out.push_str(&directive_banner('^', prefix, reference));
        }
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

fn c_struct_members(
    doc: &Doc,
    ctx: &ClassCtx,
    cls: usize,
) -> Result<Vec<String>, String> {
    let mut members: Vec<String> = Vec::new();
    for &c in &doc.nodes[cls].children {
        if doc.nodes[c].tag == "attribute" {
            let an = attr(doc, c, "name").unwrap_or("");
            let ty = attr(doc, c, "type").unwrap_or("int");
            let context = format!("class {} attribute {}", ctx.name, an);
            reject_non_class_receiver(doc, c, &context)?;
            let _ = parse_visibility(doc, c, &context)?;
            let _ = parse_modifiers(doc, c, &[], &context)?;
            if !an.is_empty() {
                members.push(format!("    {} {};", ty, an));
            }
        }
    }
    for &s in &ctx.ordered {
        if !kids(doc, s, "history").is_empty() {
            members.push(format!("    SM_StatePtr hist_{};", state_name(doc, s)));
        }
    }
    Ok(members)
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

fn gen_c_decl_class(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let _ = parse_visibility(doc, cls, &format!("class {}", name))?;
    let mut out = format!("typedef struct {} {{\n", name);
    for m in c_struct_members(doc, &ctx, cls)? {
        out.push_str(&m);
        out.push('\n');
    }
    out.push_str(&format!("}} {};\n", name));
    let operations = class_operations(doc, cls);
    if !operations.is_empty() {
        out.push('\n');
        for op in operations {
            out.push_str(&gen_c_class_operation(doc, name, op, true)?);
        }
    }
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
    let mut out = gen_c_decl_class(doc, cls)?;
    out.push('\n');
    out.push_str(&gen_c_decl_sm(doc, cls)?);
    Ok(out)
}

fn class_operations(doc: &Doc, cls: usize) -> Vec<usize> {
    doc.nodes[cls]
        .children
        .iter()
        .copied()
        .filter(|&c| doc.nodes[c].tag == "operation")
        .collect()
}

fn class_operation_params(
    doc: &Doc,
    node: usize,
    reference: &str,
    receiver_name: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    let params = operation_params(doc, node, reference)?;
    if let Some(receiver_name) = receiver_name
        && params.iter().any(|(name, _)| name == receiver_name)
    {
        return Err(format!(
            "class operation {} parameter name '{}' conflicts with receiver",
            reference, receiver_name
        ));
    }
    Ok(params)
}

fn gen_c_class_operation(
    doc: &Doc,
    class_name: &str,
    op: usize,
    declare: bool,
) -> Result<String, String> {
    let op_name = attr(doc, op, "name").unwrap_or("").trim();
    if op_name.is_empty() {
        return Err(format!(
            "class {} has an operation with empty name",
            class_name
        ));
    }
    let reference = format!("{}::{}", class_name, op_name);
    let return_type = attr(doc, op, "type")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("void");
    let modifiers = parse_class_operation_modifiers(doc, op, &reference)?;
    let receiver_mode = parse_receiver(doc, op, &reference)?;
    let visible = parse_visibility(doc, op, &reference)?;

    let mut specifiers = Vec::new();
    if !visible {
        specifiers.push("static");
    }
    if modifiers.is_inline {
        specifiers.push("inline");
    }

    let receiver = if receiver_mode == ReceiverMode::None {
        None
    } else {
        Some("me")
    };
    let params = class_operation_params(doc, op, &reference, receiver)?;
    let mut param_list = Vec::new();
    if receiver_mode != ReceiverMode::None {
        param_list.push(if receiver_mode == ReceiverMode::Ref {
            format!("{} const * const me", class_name)
        } else {
            format!("{} * const me", class_name)
        });
    }
    for (name, ty) in params {
        param_list.push(format!("{} {}", ty, name));
    }
    let params = if param_list.is_empty() {
        "void".to_string()
    } else {
        param_list.join(", ")
    };

    let mut head = String::new();
    for specifier in specifiers {
        head.push_str(&specifier);
        head.push(' ');
    }
    head.push_str(return_type);
    head.push(' ');
    head.push_str(class_name);
    head.push('_');
    head.push_str(op_name);
    head.push('(');
    head.push_str(&params);
    head.push(')');

    if declare {
        head.push_str(";\n");
        return Ok(head);
    }

    let code = block_text(doc, op, "code").unwrap_or_default();
    if code.trim().is_empty() {
        return Err(format!(
            "class operation {} has no <code> definition",
            reference
        ));
    }
    let mut out = head;
    out.push_str(" {\n");
    push_code(&mut out, &code, "    ");
    out.push_str("}\n");
    Ok(out)
}

fn gen_c_def_class(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let mut out = String::new();
    for op in class_operations(doc, cls) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&gen_c_class_operation(doc, &ctx.name, op, false)?);
    }
    Ok(out)
}

fn gen_c_def(doc: &Doc, cls: usize) -> Result<String, String> {
    let mut out = gen_c_def_class(doc, cls)?;
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&gen_c_def_sm(doc, cls)?);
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

#[derive(Clone, Copy, Default)]
struct Modifiers {
    is_const: bool,
    is_mut: bool,
    is_inline: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReceiverMode {
    RefMut,
    Ref,
    Value,
    None,
}

fn parse_receiver(doc: &Doc, node: usize, context: &str) -> Result<ReceiverMode, String> {
    match attr(doc, node, "receiver").map(str::trim) {
        None | Some("") | Some("ref_mut") => Ok(ReceiverMode::RefMut),
        Some("ref") => Ok(ReceiverMode::Ref),
        Some("value") => Ok(ReceiverMode::Value),
        Some("none") => Ok(ReceiverMode::None),
        Some(other) => Err(format!(
            "invalid receiver `{other}` on {context}; expected `ref_mut`, `ref`, `value`, or `none`"
        )),
    }
}

fn parse_class_operation_modifiers(
    doc: &Doc,
    node: usize,
    context: &str,
) -> Result<Modifiers, String> {
    if let Some(raw) = attr(doc, node, "modifiers") {
        for word in raw.split_whitespace() {
            if matches!(word, "const" | "static" | "move") {
                return Err(format!(
                    "modifier `{word}` is not supported on {context}; use receiver attribute (`ref_mut`, `ref`, `value`, or `none`)"
                ));
            }
        }
    }
    parse_modifiers(doc, node, &["inline"], context)
}

fn reject_non_class_receiver(doc: &Doc, node: usize, context: &str) -> Result<(), String> {
    if attr(doc, node, "receiver")
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
    {
        return Err(format!(
            "receiver is only supported on class operations ({context})"
        ));
    }
    Ok(())
}

/// `public` is the default; `private` is the only explicit non-public value.
/// Visibility is the sole owner of access/linkage decisions.
fn parse_visibility(doc: &Doc, node: usize, context: &str) -> Result<bool, String> {
    match attr(doc, node, "visibility").map(str::trim) {
        None | Some("") | Some("public") => Ok(true),
        Some("private") => Ok(false),
        Some(other) => Err(format!(
            "invalid visibility `{other}` on {context}; expected `public` or `private`"
        )),
    }
}

/// Modifiers are a closed semantic vocabulary, never raw language keywords.
/// Unsupported or conflicting words are rejected instead of passed through.
fn parse_modifiers(
    doc: &Doc,
    node: usize,
    allowed: &[&str],
    context: &str,
) -> Result<Modifiers, String> {
    let raw = attr(doc, node, "modifiers").unwrap_or("");
    let mut out = Modifiers::default();
    for word in raw.split_whitespace() {
        if !allowed.contains(&word) {
            let allowed_text = if allowed.is_empty() {
                "(none)".to_string()
            } else {
                allowed.join(", ")
            };
            return Err(format!(
                "modifier `{word}` is not supported on {context}; allowed: {allowed_text}"
            ));
        }
        match word {
            "const" => out.is_const = true,
            "mut" => out.is_mut = true,
            "inline" => out.is_inline = true,
            _ => unreachable!(),
        }
    }
    if out.is_const && out.is_mut {
        return Err(format!(
            "conflicting modifiers `const` and `mut` on {context}"
        ));
    }
    Ok(out)
}

fn operation_params(
    doc: &Doc,
    node: usize,
    reference: &str,
) -> Result<Vec<(String, String)>, String> {
    let mut params = Vec::new();
    for p in kids(doc, node, "param") {
        let name = attr(doc, p, "name").unwrap_or("").trim();
        let ty = attr(doc, p, "type").unwrap_or("").trim();
        if name.is_empty() || ty.is_empty() {
            return Err(format!(
                "operation {} has a parameter with missing name or type",
                reference
            ));
        }
        params.push((name.to_string(), ty.to_string()));
    }
    Ok(params)
}

fn gen_c_package_attribute(
    doc: &Doc,
    node: usize,
    reference: &str,
    declare: bool,
) -> Result<String, String> {
    let name = attr(doc, node, "name").unwrap_or("").trim();
    if name.is_empty() {
        return Err(format!("package attribute {} has empty name", reference));
    }
    reject_non_class_receiver(doc, node, reference)?;
    let ty = attr(doc, node, "type")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("int");
    let modifiers = parse_modifiers(doc, node, &["const", "mut"], reference)?;
    let visible = parse_visibility(doc, node, reference)?;

    let mut specifiers = Vec::new();
    if !visible {
        specifiers.push("static");
    } else if declare {
        specifiers.push("extern");
    }
    if modifiers.is_const {
        specifiers.push("const");
    }

    let mut out = String::new();
    for specifier in specifiers {
        out.push_str(specifier);
        out.push(' ');
    }
    out.push_str(ty);
    out.push(' ');
    out.push_str(name);
    if !declare {
        if let Some(init) = block_text(doc, node, "code")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            out.push_str(" = ");
            out.push_str(&init);
        }
    }
    out.push_str(";\n");
    Ok(out)
}

fn gen_c_package_operation(
    doc: &Doc,
    node: usize,
    reference: &str,
    declare: bool,
) -> Result<String, String> {
    let name = attr(doc, node, "name").unwrap_or("").trim();
    if name.is_empty() {
        return Err(format!("package operation {} has empty name", reference));
    }
    reject_non_class_receiver(doc, node, reference)?;
    let return_type = attr(doc, node, "type")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("void");
    let modifiers = parse_modifiers(doc, node, &["inline"], reference)?;
    let visible = parse_visibility(doc, node, reference)?;

    let mut specifiers = Vec::new();
    if !visible {
        specifiers.push("static");
    }
    if modifiers.is_inline {
        specifiers.push("inline");
    }

    let params = operation_params(doc, node, reference)?;
    let params = if params.is_empty() {
        "void".to_string()
    } else {
        params
            .into_iter()
            .map(|(name, ty)| format!("{} {}", ty, name))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let mut head = String::new();
    for specifier in specifiers {
        head.push_str(specifier);
        head.push(' ');
    }
    head.push_str(return_type);
    head.push(' ');
    head.push_str(name);
    head.push('(');
    head.push_str(&params);
    head.push(')');

    if declare {
        head.push_str(";\n");
        return Ok(head);
    }

    let code = block_text(doc, node, "code").unwrap_or_default();
    if code.trim().is_empty() {
        return Err(format!(
            "package operation {} has no <code> definition",
            reference
        ));
    }
    let mut out = head;
    out.push_str(" {\n");
    push_code(&mut out, &code, "    ");
    out.push_str("}\n");
    Ok(out)
}

fn gen_rust_package_attribute(doc: &Doc, node: usize, reference: &str) -> Result<String, String> {
    let name = attr(doc, node, "name").unwrap_or("").trim();
    if name.is_empty() {
        return Err(format!("package attribute {} has empty name", reference));
    }
    reject_non_class_receiver(doc, node, reference)?;
    let ty = attr(doc, node, "type").unwrap_or("").trim();
    if ty.is_empty() {
        return Err(format!(
            "package attribute {} has empty type for Rust",
            reference
        ));
    }
    let init = block_text(doc, node, "code")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "package attribute {} has no <code> initializer for Rust",
                reference
            )
        })?;
    let visible = parse_visibility(doc, node, reference)?;
    let modifiers = parse_modifiers(doc, node, &["const", "mut"], reference)?;
    let keyword = if modifiers.is_const {
        "const"
    } else if modifiers.is_mut {
        "static mut"
    } else {
        "static"
    };
    let mut out = String::new();
    if visible {
        out.push_str("pub ");
    }
    out.push_str(keyword);
    out.push(' ');
    out.push_str(name);
    out.push_str(": ");
    out.push_str(ty);
    out.push_str(" = ");
    out.push_str(&init);
    out.push_str(";\n");
    Ok(out)
}

fn gen_rust_package_operation(doc: &Doc, node: usize, reference: &str) -> Result<String, String> {
    let name = attr(doc, node, "name").unwrap_or("").trim();
    if name.is_empty() {
        return Err(format!("package operation {} has empty name", reference));
    }
    reject_non_class_receiver(doc, node, reference)?;
    let params = operation_params(doc, node, reference)?;
    let params = params
        .into_iter()
        .map(|(name, ty)| format!("{}: {}", name, ty))
        .collect::<Vec<_>>()
        .join(", ");
    let return_type = attr(doc, node, "type").unwrap_or("").trim();
    let return_suffix = if return_type.is_empty() || return_type == "void" {
        String::new()
    } else {
        format!(" -> {}", return_type)
    };
    let code = block_text(doc, node, "code").unwrap_or_default();
    if code.trim().is_empty() {
        return Err(format!(
            "package operation {} has no <code> definition",
            reference
        ));
    }
    let visible = parse_visibility(doc, node, reference)?;
    let modifiers = parse_modifiers(doc, node, &["const", "inline"], reference)?;

    let mut out = String::new();
    if modifiers.is_inline {
        out.push_str("#[inline]\n");
    }
    if visible {
        out.push_str("pub ");
    }
    if modifiers.is_const {
        out.push_str("const ");
    }
    out.push_str("fn ");
    out.push_str(name);
    out.push('(');
    out.push_str(&params);
    out.push(')');
    out.push_str(&return_suffix);
    out.push_str(" {\n");
    push_code(&mut out, &code, "    ");
    out.push_str("}\n");
    Ok(out)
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

fn gen_c_def_sm(doc: &Doc, cls: usize) -> Result<String, String> {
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

fn gen_rust_decl_class(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let name = &ctx.name;
    let cname = name;
    let class_visible = parse_visibility(doc, cls, &format!("class {}", name))?;
    let mut out = format!(
        "{}struct {} {{\n",
        if class_visible { "pub " } else { "" },
        cname
    );
    for &c in &doc.nodes[cls].children {
        if doc.nodes[c].tag == "attribute" {
            let an = attr(doc, c, "name").unwrap_or("");
            let ty = attr(doc, c, "type").unwrap_or("");
            let context = format!("class {} attribute {}", name, an);
            reject_non_class_receiver(doc, c, &context)?;
            let visible = parse_visibility(doc, c, &context)?;
            let _ = parse_modifiers(doc, c, &[], &context)?;
            if !an.is_empty() {
                out.push_str(&format!(
                    "    {}{}: {},\n",
                    if visible { "pub " } else { "" },
                    an,
                    ty
                ));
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

fn gen_rust_def_class(doc: &Doc, cls: usize) -> Result<String, String> {
    let ctx = build_ctx(doc, cls)?;
    let class_name = &ctx.name;
    let operations = class_operations(doc, cls);
    if operations.is_empty() {
        return Ok(String::new());
    }
    let mut out = format!("impl {} {{\n", class_name);
    for op in operations {
        let op_name = attr(doc, op, "name").unwrap_or("").trim();
        if op_name.is_empty() {
            return Err(format!(
                "class {} has an operation with empty name",
                class_name
            ));
        }
        let reference = format!("{}::{}", class_name, op_name);
        let modifiers = parse_class_operation_modifiers(doc, op, &reference)?;
        let receiver_mode = parse_receiver(doc, op, &reference)?;
        let receiver_name = if receiver_mode == ReceiverMode::None {
            None
        } else {
            Some("self")
        };
        let params = class_operation_params(doc, op, &reference, receiver_name)?;
        let code = block_text(doc, op, "code").unwrap_or_default();
        if code.trim().is_empty() {
            return Err(format!(
                "class operation {} has no <code> definition",
                reference
            ));
        }
        let return_type = attr(doc, op, "type").unwrap_or("").trim();
        let return_suffix = if return_type.is_empty() || return_type == "void" {
            String::new()
        } else {
            format!(" -> {}", return_type)
        };
        let visible = parse_visibility(doc, op, &reference)?;
        if modifiers.is_inline {
            out.push_str("    #[inline]\n");
        }
        out.push_str("    ");
        if visible {
            out.push_str("pub ");
        }
        out.push_str("fn ");
        out.push_str(op_name);
        out.push('(');
        let mut param_list = Vec::new();
        if receiver_mode != ReceiverMode::None {
            let receiver = match receiver_mode {
                ReceiverMode::Value => "self",
                ReceiverMode::Ref => "&self",
                ReceiverMode::RefMut => "&mut self",
                ReceiverMode::None => unreachable!(),
            };
            param_list.push(receiver.to_string());
        }
        for (name, ty) in params {
            param_list.push(format!("{name}: {ty}"));
        }
        out.push_str(&param_list.join(", "));
        out.push(')');
        out.push_str(&return_suffix);
        out.push_str(" {\n");
        push_code(&mut out, &code, "        ");
        out.push_str("    }\n");
    }
    out.push_str("}\n");
    Ok(out)
}

fn gen_rust_def(doc: &Doc, cls: usize) -> Result<String, String> {
    let mut out = gen_rust_def_class(doc, cls)?;
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&gen_rust_def_sm(doc, cls)?);
    Ok(out)
}

fn gen_rust_decl(doc: &Doc, cls: usize) -> Result<String, String> {
    gen_rust_decl_class(doc, cls)
}
