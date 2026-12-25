//! qmodel-1 XML reader / canonical writer.
//! Port of js/qmodel-xml.js from QuantumLeaps/ai-statechart (MIT, see models/LICENSE.ai-statechart).

use std::fmt;

pub const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
pub const FORMAT: &str = "qmodel-1";
pub const CATCH_ALL: &str = "CATCH_ALL";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug)]
pub struct Problem {
    pub sev: Severity,
    pub line: usize,
    pub msg: String,
}

#[derive(Clone, Debug)]
pub struct ParseError {
    pub msg: String,
    pub line: usize,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}
impl std::error::Error for ParseError {}

#[derive(Clone, Debug)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<usize>,
    pub parent: Option<usize>,
    /// Block content (for elements in BLOCKS); None for non-block elements.
    pub lines: Option<Vec<String>>,
    /// 1-based line of the start tag.
    pub line: usize,
    /// Last line of the start tag.
    pub tag_end_line: usize,
    /// Line of the end tag (or of the self-closing tag).
    pub end_line: usize,
    pub self_closed: bool,
    pub plain_text: bool,
    pub cdata_count: usize,
    pub cdata_line: usize,
    pub cdata_end_line: usize,
}

#[derive(Clone, Debug)]
pub struct Doc {
    /// Normalized text (CRLF/CR folded to LF).
    pub text: String,
    /// Arena; root is at Doc::root.
    pub nodes: Vec<Node>,
    pub root: usize,
    pub problems: Vec<Problem>,
}

pub fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "doc" | "entry" | "exit" | "guard" | "action" | "code" | "text" | "prologue"
    )
}

pub(crate) fn is_zero(tag: &str) -> bool {
    matches!(
        tag,
        "model" | "package" | "class" | "operation" | "statechart" | "state" | "file"
    )
}

fn blank_before(tag: &str) -> bool {
    matches!(
        tag,
        "package" | "class" | "attribute" | "operation" | "statechart" | "state" | "file"
    )
}

pub fn attr<'a>(doc: &'a Doc, idx: usize, key: &str) -> Option<&'a str> {
    doc.nodes[idx]
        .attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

pub fn kids(doc: &Doc, idx: usize, tag: &str) -> Vec<usize> {
    doc.nodes[idx]
        .children
        .iter()
        .copied()
        .filter(|&c| doc.nodes[c].tag == tag)
        .collect()
}

pub fn block_text(doc: &Doc, idx: usize, tag: &str) -> Option<String> {
    kids(doc, idx, tag).into_iter().next().map(|b| {
        doc.nodes[b]
            .lines
            .as_ref()
            .map(|l| l.join("\n"))
            .unwrap_or_default()
    })
}

pub fn trig_list(v: &str) -> Vec<&str> {
    v.split(',').map(|x| x.trim()).collect()
}

pub fn normalize_newlines(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\r' {
            if it.peek() == Some(&'\n') {
                it.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

fn read_name(s: &str, i: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if i >= b.len() || !(b[i].is_ascii_alphabetic() || b[i] == b'_') {
        return None;
    }
    let mut j = i + 1;
    while j < b.len()
        && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] == b'.' || b[j] == b'-')
    {
        j += 1;
    }
    Some((s[i..j].to_string(), j))
}

fn decode_entities(s: &str, line: usize) -> Result<String, ParseError> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(j) = after.find(';') else {
            return Err(ParseError {
                msg: "bare \"&\" (write &amp;)".into(),
                line,
            });
        };
        let ent = &after[..j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16)
                .ok()
                .and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => {
                return Err(ParseError {
                    msg: "bare \"&\" (write &amp;)".into(),
                    line,
                });
            }
        }
        rest = &after[j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn block_lines(raw: &str) -> Vec<String> {
    let mut s = raw;
    if let Some(stripped) = s.strip_prefix('\n') {
        s = stripped;
    }
    let nl = s.rfind('\n');
    let last = match nl {
        Some(i) => &s[i + 1..],
        None => s,
    };
    if last.chars().all(|c| c == ' ' || c == '\t') {
        s = match nl {
            Some(i) => &s[..=i],
            None => "",
        };
    }
    if s.is_empty() {
        return vec![];
    }
    if let Some(stripped) = s.strip_suffix('\n') {
        s = stripped;
    }
    s.split('\n').map(|x| x.to_string()).collect()
}

pub fn parse(text: &str) -> Result<Doc, ParseError> {
    let src = normalize_newlines(text);
    let b = src.as_bytes();
    let len = b.len();
    let mut pos = 0usize;
    let mut line = 1usize;
    let mut problems: Vec<Problem> = Vec::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut root: Option<usize> = None;
    let mut block_raw: Option<String> = None;
    let mut block_owner: Option<usize> = None;

    macro_rules! adv {
        ($n:expr) => {{
            let n: usize = $n;
            for i in 0..n {
                if b[pos + i] == b'\n' {
                    line += 1;
                }
            }
            pos += n;
        }};
    }
    macro_rules! warn {
        ($sev:expr, $msg:expr, $ln:expr) => {
            problems.push(Problem {
                sev: $sev,
                line: $ln,
                msg: $msg.to_string(),
            })
        };
    }

    // BOM
    if src.starts_with('\u{feff}') {
        adv!(3);
    }
    if src[pos..].starts_with("<?xml") {
        match src[pos..].find("?>") {
            Some(i) => {
                let n = i + 2;
                adv!(n);
            }
            None => {
                return Err(ParseError {
                    msg: "unterminated XML declaration".into(),
                    line,
                });
            }
        }
    } else {
        warn!(Severity::Warning, "missing XML declaration", 1);
    }

    while pos < len {
        let lt = src[pos..].find('<').map(|i| pos + i);
        let text_end = lt.unwrap_or(len);
        if text_end > pos {
            let t = &src[pos..text_end];
            let top = stack.last().copied();
            if let Some(ti) = top {
                if is_block(&nodes[ti].tag) {
                    let decoded = decode_entities(t, line)?;
                    block_raw.as_mut().unwrap().push_str(&decoded);
                    if !t.trim().is_empty() {
                        nodes[ti].plain_text = true;
                    }
                } else if !t.trim().is_empty() {
                    return Err(ParseError {
                        msg: format!(
                            "text outside a block element: \"{}\"",
                            t.trim().chars().take(30).collect::<String>()
                        ),
                        line,
                    });
                }
            } else if !t.trim().is_empty() {
                return Err(ParseError {
                    msg: format!(
                        "text outside a block element: \"{}\"",
                        t.trim().chars().take(30).collect::<String>()
                    ),
                    line,
                });
            }
            adv!(text_end - pos);
            if lt.is_none() {
                break;
            }
        }
        if src[pos..].starts_with("<![CDATA[") {
            let top = stack.last().copied();
            let Some(ti) = top else {
                return Err(ParseError {
                    msg: "CDATA outside a block element".into(),
                    line,
                });
            };
            if !is_block(&nodes[ti].tag) {
                return Err(ParseError {
                    msg: "CDATA outside a block element".into(),
                    line,
                });
            }
            let e = src[pos + 9..]
                .find("]]>")
                .map(|i| pos + 9 + i)
                .ok_or_else(|| ParseError {
                    msg: "unterminated CDATA section".into(),
                    line,
                })?;
            block_raw.as_mut().unwrap().push_str(&src[pos + 9..e]);
            nodes[ti].cdata_count += 1;
            nodes[ti].cdata_line = line;
            adv!(e - pos);
            nodes[ti].cdata_end_line = line;
            adv!(3);
        } else if src[pos..].starts_with("<!--") {
            let e = src[pos..]
                .find("-->")
                .map(|i| pos + i)
                .ok_or_else(|| ParseError {
                    msg: "unterminated comment".into(),
                    line,
                })?;
            warn!(
                Severity::Error,
                "comments are not part of the format and are dropped by the writer (use <doc>)",
                line
            );
            adv!(e + 3 - pos);
        } else if src[pos..].starts_with("<!") || src[pos..].starts_with("<?") {
            return Err(ParseError {
                msg: "DOCTYPE and processing instructions are not allowed".into(),
                line,
            });
        } else if src[pos..].starts_with("</") {
            let end_tag_line = line;
            let Some((ename, npos)) = read_name(&src, pos + 2) else {
                return Err(ParseError {
                    msg: "malformed end tag".into(),
                    line,
                });
            };
            adv!(npos - pos);
            let mut ws = 0;
            while pos + ws < len && matches!(b[pos + ws], b' ' | b'\t' | b'\n' | b'\r') {
                ws += 1;
            }
            adv!(ws);
            if pos >= len || b[pos] != b'>' {
                return Err(ParseError {
                    msg: "malformed end tag".into(),
                    line,
                });
            }
            adv!(1);
            let Some(top) = stack.pop() else {
                return Err(ParseError {
                    msg: format!("</{}> does not match <(none)>", ename),
                    line,
                });
            };
            if nodes[top].tag != ename {
                return Err(ParseError {
                    msg: format!("</{}> does not match <{}>", ename, nodes[top].tag),
                    line,
                });
            }
            if is_block(&nodes[top].tag) {
                let raw = block_raw.take().unwrap_or_default();
                nodes[top].lines = Some(block_lines(&raw));
                block_owner = None;
            }
            nodes[top].end_line = end_tag_line;
        } else {
            let start_line = line;
            let Some((tag, npos)) = read_name(&src, pos + 1) else {
                return Err(ParseError {
                    msg: "malformed tag".into(),
                    line,
                });
            };
            adv!(npos - pos);
            let mut attrs: Vec<(String, String)> = Vec::new();
            let mut seen: Vec<String> = Vec::new();
            let mut self_closed = false;
            loop {
                let mut ws = 0;
                while pos + ws < len && matches!(b[pos + ws], b' ' | b'\t' | b'\n' | b'\r') {
                    ws += 1;
                }
                adv!(ws);
                if src[pos..].starts_with("/>") {
                    adv!(2);
                    self_closed = true;
                    break;
                }
                if src[pos..].starts_with('>') {
                    adv!(1);
                    break;
                }
                if ws == 0 {
                    return Err(ParseError {
                        msg: format!("malformed attribute in <{}>", tag),
                        line,
                    });
                }
                let Some((aname, anpos)) = read_name(&src, pos) else {
                    return Err(ParseError {
                        msg: format!("malformed attribute in <{}>", tag),
                        line,
                    });
                };
                adv!(anpos - pos);
                let mut aws = 0;
                while pos + aws < len && matches!(b[pos + aws], b' ' | b'\t' | b'\n' | b'\r') {
                    aws += 1;
                }
                adv!(aws);
                if pos >= len || b[pos] != b'=' {
                    return Err(ParseError {
                        msg: format!("malformed attribute in <{}>", tag),
                        line,
                    });
                }
                adv!(1);
                let mut aws = 0;
                while pos + aws < len && matches!(b[pos + aws], b' ' | b'\t' | b'\n' | b'\r') {
                    aws += 1;
                }
                adv!(aws);
                if pos >= len || (b[pos] != b'"' && b[pos] != b'\'') {
                    return Err(ParseError {
                        msg: format!("malformed attribute in <{}>", tag),
                        line,
                    });
                }
                let quote = b[pos];
                adv!(1);
                let vstart = pos;
                let mut vend = pos;
                while vend < len && b[vend] != quote && b[vend] != b'<' {
                    vend += 1;
                }
                if vend >= len || b[vend] != quote {
                    return Err(ParseError {
                        msg: format!("malformed attribute in <{}>", tag),
                        line,
                    });
                }
                let value = decode_entities(&src[vstart..vend], line)?;
                adv!(vend - pos + 1);
                if seen.iter().any(|s| s == &aname) {
                    return Err(ParseError {
                        msg: format!("duplicate attribute {}", aname),
                        line,
                    });
                }
                seen.push(aname.clone());
                attrs.push((aname, value));
            }
            let tag_end_line = line;
            let end_line = if self_closed { line } else { 0 };
            let block = is_block(&tag);
            let idx = nodes.len();
            nodes.push(Node {
                tag: tag.clone(),
                attrs,
                children: Vec::new(),
                parent: None,
                lines: if block && self_closed {
                    Some(Vec::new())
                } else {
                    None
                },
                line: start_line,
                tag_end_line,
                end_line,
                self_closed,
                plain_text: false,
                cdata_count: 0,
                cdata_line: 0,
                cdata_end_line: 0,
            });
            let parent = stack.last().copied();
            if let Some(pi) = parent {
                if is_block(&nodes[pi].tag) {
                    return Err(ParseError {
                        msg: format!("element <{}> inside block <{}>", tag, nodes[pi].tag),
                        line: start_line,
                    });
                }
                nodes[pi].children.push(idx);
                nodes[idx].parent = Some(pi);
            } else if root.is_some() {
                return Err(ParseError {
                    msg: "more than one root element".into(),
                    line: start_line,
                });
            } else {
                root = Some(idx);
            }
            if block {
                if !self_closed {
                    block_raw = Some(String::new());
                    block_owner = Some(idx);
                }
            }
            if !self_closed {
                stack.push(idx);
            }
        }
    }
    let _ = block_owner;
    if let Some(&top) = stack.last() {
        return Err(ParseError {
            msg: format!("<{}> is not closed", nodes[top].tag),
            line,
        });
    }
    let Some(root) = root else {
        return Err(ParseError {
            msg: "no root element".into(),
            line,
        });
    };
    Ok(Doc {
        text: src,
        nodes,
        root,
        problems,
    })
}

// ------------------------------------------------------------------ writer --

pub fn esc_attr(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

pub(crate) fn attr_order(tag: &str) -> &'static [&'static str] {
    match tag {
        "model" => &["format", "framework", "codegen"],
        "package" => &["name"],
        "class" => &["name", "super", "visibility"],
        "attribute" => &["name", "type", "visibility", "modifiers"],
        "operation" => &["name", "type", "visibility", "receiver", "modifiers"],
        "param" => &["name", "type"],
        "trace" => &["ref"],
        "statechart" => &["evt"],
        "state" => &["name", "super"],
        "initial" => &["target"],
        "history" => &["type", "target"],
        "tran" => &["trig", "target", "via"],
        "choice" => &["target", "via"],
        "else" => &["target", "via"],
        "file" => &["path"],
        _ if is_block(tag) => &[],
        _ => &[],
    }
}

pub(crate) fn rank(parent: &str, tag: &str) -> i32 {
    const BRANCH: &[&str] = &["choice", "else"];
    let list: &[&str] = match parent {
        "model" => &["doc", "package", "file"],
        "package" => &[
            "doc",
            "trace",
            "attribute",
            "operation",
            "@class",
            "@package",
        ],
        "class" => &["doc", "trace", "attribute", "operation", "statechart"],
        "attribute" => &["doc", "trace", "code"],
        "operation" => &["doc", "trace", "param", "code"],
        "statechart" => &["doc", "initial", "state"],
        "state" => &[
            "doc", "trace", "prologue", "entry", "exit", "initial", "history", "tran",
        ],
        "initial" => &["action"],
        "history" => &["action"],
        "tran" => &["doc", "trace", "action", "@branch"],
        "choice" => &["guard", "action", "@branch"],
        "else" => &["action", "@branch"],
        "file" => &["doc", "text"],
        _ => &[],
    };
    for (i, item) in list.iter().enumerate() {
        if *item == tag
            || (*item == "@class" && tag == "class")
            || (*item == "@package" && tag == "package")
            || (*item == "@branch" && BRANCH.contains(&tag))
        {
            return i as i32;
        }
    }
    -1
}

fn canon_value(tag: &str, k: &str, v: &str) -> String {
    if tag == "tran" && k == "trig" {
        trig_list(v).join(", ")
    } else {
        v.to_string()
    }
}

fn sorted_attrs_for(tag: &str, attrs: &[(String, String)]) -> Vec<(String, String)> {
    let order = attr_order(tag);
    let mut out: Vec<(String, String)> = Vec::new();
    for &k in order {
        if let Some((_, v)) = attrs.iter().find(|(ak, _)| ak == k) {
            out.push((k.to_string(), canon_value(tag, k, v)));
        }
    }
    for (k, v) in attrs {
        if !order.contains(&k.as_str()) {
            out.push((k.clone(), v.clone()));
        }
    }
    out
}

/// Canonical start tag line (indent + attributes in canonical order + `>` or `/>`).
pub(crate) fn canonical_head(tag: &str, attrs: &[(String, String)], self_closed: bool) -> String {
    let ind = if is_zero(tag) { "" } else { "    " };
    format!(
        "{}<{}{}{}",
        ind,
        tag,
        sorted_attrs_for(tag, attrs)
            .iter()
            .map(|(k, v)| format!(" {}=\"{}\"", k, esc_attr(v)))
            .collect::<String>(),
        if self_closed { "/>" } else { ">" }
    )
}

fn sorted_children(doc: &Doc, idx: usize) -> Vec<usize> {
    let n = &doc.nodes[idx];
    let mut v: Vec<(usize, i32, usize)> = n
        .children
        .iter()
        .enumerate()
        .map(|(i, &c)| (c, rank(&n.tag, &doc.nodes[c].tag), i))
        .collect();
    v.sort_by_key(|&(_, r, i)| (if r < 0 { 1_000_000_000 } else { r }, i));
    v.into_iter().map(|(c, _, _)| c).collect()
}

fn write_node(doc: &Doc, idx: usize, out: &mut Vec<String>) {
    let n = &doc.nodes[idx];
    let ind = if is_zero(&n.tag) { "" } else { "    " };
    if blank_before(&n.tag) {
        out.push(String::new());
    }
    let head = canonical_head(&n.tag, &n.attrs, false);
    if is_block(&n.tag) {
        out.push(format!("{}<![CDATA[", head));
        for l in n.lines.as_ref().map(|v| v.as_slice()).unwrap_or(&[]) {
            out.push(l.clone());
        }
        out.push(format!("{}]]></{}>", ind, n.tag));
    } else if n.children.is_empty() {
        out.push(canonical_head(&n.tag, &n.attrs, true));
    } else {
        out.push(head);
        for c in sorted_children(doc, idx) {
            write_node(doc, c, out);
        }
        if n.tag == "model" {
            out.push(String::new());
        }
        out.push(format!("{}</{}>", ind, n.tag));
    }
}

pub fn write(doc: &Doc) -> String {
    let mut out = vec![XML_DECL.to_string()];
    write_node(doc, doc.root, &mut out);
    let mut s = out.join("\n");
    s.push('\n');
    s
}
