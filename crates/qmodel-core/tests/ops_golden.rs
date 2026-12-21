use qmodel_core::ops::{self, Edit, OpError};
use serde_json::Value;
use std::collections::HashMap;

fn edits_from_json(v: &Value) -> Vec<Edit> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|e| Edit {
            line: e["line"].as_u64().unwrap() as usize,
            del: e["del"].as_u64().unwrap() as usize,
            ins: e["ins"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect(),
        })
        .collect()
}

fn opt_str(v: &Value) -> Option<&str> {
    if v.is_null() {
        None
    } else {
        Some(v.as_str().unwrap())
    }
}

fn usize_arg(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

fn i32_arg(v: &Value) -> i32 {
    v.as_i64().unwrap() as i32
}

#[test]
fn ops_match_reference_golden() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/ops_golden.json")).unwrap();
    let texts: HashMap<String, String> = fx["texts"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    let cases = fx["cases"].as_array().unwrap();
    let (mut ok, mut err) = (0usize, 0usize);

    for c in cases {
        let name = c["name"].as_str().unwrap();
        let model = c["model"].as_str().unwrap();
        let text = &texts[model];
        let op = c["op"].as_str().unwrap();
        let a = c["args"].as_array().unwrap();

        let res: Result<Vec<Edit>, OpError> = match op {
            "rename_state" => ops::rename_state(
                text,
                opt_str(&a[0]),
                a[1].as_str().unwrap(),
                a[2].as_str().unwrap(),
            ),
            "set_target" => ops::set_target(
                text,
                opt_str(&a[0]),
                a[1].as_str().unwrap(),
                a[2].as_str().unwrap(),
                a[3].as_str().unwrap(),
            ),
            "add_tran" => ops::add_tran(
                text,
                opt_str(&a[0]),
                a[1].as_str().unwrap(),
                a[2].as_str().unwrap(),
                opt_str(&a[3]),
            ),
            "delete_tran" => ops::delete_tran(
                text,
                opt_str(&a[0]),
                a[1].as_str().unwrap(),
                a[2].as_str().unwrap(),
                usize_arg(&a[3]),
            ),
            "delete_block" => ops::delete_block(
                text,
                opt_str(&a[0]),
                a[1].as_str().unwrap(),
                a[2].as_str().unwrap(),
            ),
            "move_tran" => ops::move_tran(
                text,
                opt_str(&a[0]),
                a[1].as_str().unwrap(),
                usize_arg(&a[2]),
                i32_arg(&a[3]),
            ),
            "move_state" => {
                ops::move_state(text, opt_str(&a[0]), a[1].as_str().unwrap(), i32_arg(&a[2]))
            }
            "delete_state" => ops::delete_state(text, opt_str(&a[0]), a[1].as_str().unwrap()),
            "set_block" => {
                let lines: Vec<String> = a[3]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_string())
                    .collect();
                ops::set_block(
                    text,
                    opt_str(&a[0]),
                    a[1].as_str().unwrap(),
                    a[2].as_str().unwrap(),
                    &lines,
                )
            }
            "reparent" => {
                ops::reparent(text, opt_str(&a[0]), a[1].as_str().unwrap(), opt_str(&a[2]))
            }
            "outdent" => ops::outdent(text, opt_str(&a[0]), a[1].as_str().unwrap()),
            "set_attribute" => ops::set_attribute(
                text,
                usize_arg(&a[0]),
                a[1].as_str().unwrap(),
                opt_str(&a[2]),
            ),
            "add_branch" => ops::add_branch(text, usize_arg(&a[0]), opt_str(&a[1])),
            "delete_branch" => ops::delete_branch(text, usize_arg(&a[0])),
            "move_branch" => ops::move_branch(text, usize_arg(&a[0]), i32_arg(&a[1])),
            "set_guard" => ops::set_guard(text, usize_arg(&a[0]), a[1].as_str().unwrap()),
            "set_history" => {
                ops::set_history(text, opt_str(&a[0]), a[1].as_str().unwrap(), opt_str(&a[2]))
            }
            "connect" => ops::connect(
                text,
                usize_arg(&a[0]),
                a[1].as_str().unwrap(),
                opt_str(&a[2]),
            ),
            other => panic!("unknown op in fixture: {}", other),
        };

        let expected_err = c["error"].as_str();
        match (res, expected_err) {
            (Err(e), Some(msg)) => {
                assert_eq!(e.msg, msg, "error message mismatch in case {:?}", name);
                err += 1;
            }
            (Ok(edits), None) => {
                let expected_edits = edits_from_json(&c["edits"]);
                assert_eq!(edits, expected_edits, "edits mismatch in case {:?}", name);
                let ap = ops::apply(text, &edits).unwrap();
                assert_eq!(
                    ap.text,
                    c["text_after"].as_str().unwrap(),
                    "text mismatch in case {:?}",
                    name
                );
                assert_eq!(
                    ap.inverse,
                    edits_from_json(&c["inverse"]),
                    "inverse mismatch in case {:?}",
                    name
                );
                assert_eq!(
                    ops::apply(&ap.text, &ap.inverse).unwrap().text,
                    *text,
                    "inverse did not restore text in case {:?}",
                    name
                );
                assert_eq!(
                    ops::lines_touched(&edits),
                    c["lines_touched"].as_u64().unwrap() as usize,
                    "lines_touched mismatch in case {:?}",
                    name
                );
                ok += 1;
            }
            (Err(e), None) => panic!("unexpected error in case {:?}: {}", name, e.msg),
            (Ok(_), Some(msg)) => panic!("expected error in case {:?}: {}, got Ok", name, msg),
        }
    }
    assert_eq!(ok, 38, "successful cases");
    assert_eq!(err, 34, "error cases");
}

#[test]
fn apply_rejects_overlapping_edits() {
    let text = "a\nb\nc\n";
    let edits = vec![
        Edit {
            line: 1,
            del: 2,
            ins: vec![],
        },
        Edit {
            line: 2,
            del: 1,
            ins: vec![],
        },
    ];
    assert_eq!(
        ops::apply(text, &edits).unwrap_err().msg,
        "overlapping edits"
    );
}

#[test]
fn set_attributes_applies_changes_in_order() {
    let text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\">\n\n<package name=\"P\">\n\n<class name=\"C\" super=\"QHsm\">\n\n<statechart>\n    <initial target=\"a\"/>\n\n<state name=\"a\">\n    <tran trig=\"E\" target=\"a\"/>\n</state>\n</statechart>\n</class>\n</package>\n\n</model>\n";
    let doc = qmodel_core::xml::parse(text).unwrap();
    let tran = doc.nodes.iter().position(|n| n.tag == "tran").unwrap();
    let line = doc.nodes[tran].line;
    let edits =
        ops::set_attributes(text, line, &[("target", None), ("via", Some("history"))]).unwrap();
    let out = ops::apply(text, &edits).unwrap().text;
    assert!(
        out.contains("<tran trig=\"E\" via=\"history\"/>"),
        "got: {}",
        out
    );
}

#[test]
fn block_at_edits_tran_action() {
    // pelican offline's TIMEOUT is an internal transition with an action block
    let text = include_str!("fixtures/models/pelican.qmodel");
    let doc = qmodel_core::xml::parse(text).unwrap();
    let tran = doc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "tran"
                && n.attrs.iter().any(|(k, v)| k == "trig" && v == "TIMEOUT")
                && n.children.iter().any(|&c| doc.nodes[c].tag == "action")
        })
        .unwrap();
    let line = tran.line;
    let edits = ops::set_block_at(text, line, "action", &["x = 1;".to_string()]).unwrap();
    let out = ops::apply(text, &edits).unwrap().text;
    assert!(out.contains("<![CDATA[\nx = 1;\n    ]]></action>"));
    let back = ops::delete_block_at(&out, line, "action").unwrap();
    let out2 = ops::apply(&out, &back).unwrap().text;
    assert!(
        out2.contains("<tran trig=\"TIMEOUT\"/>"),
        "got {}",
        &out2[out2.find("TIMEOUT").unwrap() - 60..out2.find("TIMEOUT").unwrap() + 40]
    );
    assert_eq!(
        ops::set_block_at(text, 9999, "action", &[])
            .unwrap_err()
            .msg,
        "no element starts on line 9999"
    );
    let err = ops::delete_block_at(text, line, "guard").unwrap_err();
    assert_eq!(err.msg, "no guard in <tran>");
}

#[test]
fn set_or_add_entry_exit_block() {
    let text = include_str!("fixtures/models/toaster.qmodel");
    // off has entry but no exit: exit must be inserted after entry (canonical tree order)
    let edits = ops::set_or_add_block(text, None, "off", "exit", &["// bye".to_string()]).unwrap();
    let out = ops::apply(text, &edits).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let doc = qmodel_core::xml::parse(&out).unwrap();
    let off = doc
        .nodes
        .iter()
        .find(|n| n.tag == "state" && n.attrs.iter().any(|(k, v)| k == "name" && v == "off"))
        .unwrap();
    let tags: Vec<&str> = off
        .children
        .iter()
        .map(|&c| doc.nodes[c].tag.as_str())
        .collect();
    assert_eq!(tags, vec!["entry", "exit"]);
    // replacing an existing block gives the same edit as set_block
    let a = ops::set_block(text, None, "doorClosed", "entry", &["x();".to_string()]).unwrap();
    let b =
        ops::set_or_add_block(text, None, "doorClosed", "entry", &["x();".to_string()]).unwrap();
    assert_eq!(a, b);
    // self-closing state -> open state with entry child
    let pc = include_str!("fixtures/models/pelican-choice.qmodel");
    let edits2 =
        ops::set_or_add_block(pc, None, "carsEnabled", "entry", &["init();".to_string()]).unwrap();
    let out2 = ops::apply(pc, &edits2).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out2).unwrap()),
        out2
    );
    let doc2 = qmodel_core::xml::parse(&out2).unwrap();
    let st = doc2
        .nodes
        .iter()
        .find(|n| {
            n.tag == "state"
                && n.attrs
                    .iter()
                    .any(|(k, v)| k == "name" && v == "carsEnabled")
        })
        .unwrap();
    assert!(!st.self_closed);
    assert!(st.children.iter().any(|&c| doc2.nodes[c].tag == "entry"));
    // ]]> rejection
    assert_eq!(
        ops::set_or_add_block(text, None, "off", "entry", &["]]>".to_string()])
            .unwrap_err()
            .msg,
        "\"]]>\" in code"
    );
    assert_eq!(
        ops::set_or_add_block(text, None, "off", "guard", &[])
            .unwrap_err()
            .msg,
        "unsupported block: guard"
    );
}

#[test]
fn sync_entry_exit_auto_add_remove_and_layout_hides_empty() {
    let text = include_str!("fixtures/models/toaster.qmodel");
    // layout hides the empty <exit> of doorClosed: 6 entry rows, 2 exit rows (heating, doorOpen)
    let doc = qmodel_core::xml::parse(text).unwrap();
    let lay = qmodel_core::layout::layout(&doc, &std::collections::HashSet::new(), false, false);
    let entries = lay
        .rows
        .iter()
        .filter(|r| r.kind == qmodel_core::layout::RowKind::Entry)
        .count();
    let exits = lay
        .rows
        .iter()
        .filter(|r| r.kind == qmodel_core::layout::RowKind::Exit)
        .count();
    assert_eq!(
        (entries, exits),
        (6, 2),
        "empty entry/exit rows must be hidden"
    );

    // empty content on a state with no exit block is a no-op (no error)
    let noop = ops::sync_state_block(text, None, "off", "exit", &["".to_string()]).unwrap();
    assert!(noop.is_empty());

    // empty content removes an existing (empty) block: doorClosed has an empty <exit>
    let rm = ops::sync_state_block(text, None, "doorClosed", "exit", &["   ".to_string()]).unwrap();
    let out = ops::apply(text, &rm).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let d2 = qmodel_core::xml::parse(&out).unwrap();
    let dc = d2
        .nodes
        .iter()
        .find(|n| {
            n.tag == "state"
                && n.attrs
                    .iter()
                    .any(|(k, v)| k == "name" && v == "doorClosed")
        })
        .unwrap();
    assert!(!dc.children.iter().any(|&c| d2.nodes[c].tag == "exit"));

    // non-empty adds the block; clearing removes it and restores a self-closing state
    let pc = include_str!("fixtures/models/pelican-choice.qmodel");
    let add =
        ops::sync_state_block(pc, None, "carsEnabled", "entry", &["init();".to_string()]).unwrap();
    let added = ops::apply(pc, &add).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&added).unwrap()),
        added
    );
    let del =
        ops::sync_state_block(&added, None, "carsEnabled", "entry", &["".to_string()]).unwrap();
    let back = ops::apply(&added, &del).unwrap().text;
    assert_eq!(back, pc);
}

#[test]
fn sync_action_block_add_remove_roundtrip() {
    let text = include_str!("fixtures/models/toaster.qmodel");
    // OPEN tran is self-closing and has no action: adding an action expands it, clearing restores it
    let doc = qmodel_core::xml::parse(text).unwrap();
    let line = doc
        .nodes
        .iter()
        .find(|n| n.tag == "tran" && n.attrs.iter().any(|(k, v)| k == "trig" && v == "OPEN"))
        .unwrap()
        .line;
    let add = ops::sync_block_at(text, line, "action", &["do_it();".to_string()]).unwrap();
    let added = ops::apply(text, &add).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&added).unwrap()),
        added
    );
    let del = ops::sync_block_at(&added, line, "action", &["".to_string()]).unwrap();
    let back = ops::apply(&added, &del).unwrap().text;
    assert_eq!(back, text);
    // deleting an existing action (pelican offline TIMEOUT internal transition)
    let pel = include_str!("fixtures/models/pelican.qmodel");
    let pdoc = qmodel_core::xml::parse(pel).unwrap();
    let pl = pdoc
        .nodes
        .iter()
        .find(|n| n.tag == "tran" && n.children.iter().any(|&c| pdoc.nodes[c].tag == "action"))
        .unwrap()
        .line;
    let del2 = ops::sync_block_at(pel, pl, "action", &[]).unwrap();
    let removed = ops::apply(pel, &del2).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&removed).unwrap()),
        removed
    );
    let pd2 = qmodel_core::xml::parse(&removed).unwrap();
    assert!(!pd2.nodes.iter().any(|n| n.tag == "action" && n.line == pl));
    // empty on element without action is a no-op
    assert!(
        ops::sync_block_at(text, line, "action", &[" ".to_string()])
            .unwrap()
            .is_empty()
    );
}

#[test]
fn sync_initial_action_block() {
    let pel = include_str!("fixtures/models/pelican.qmodel");
    let doc = qmodel_core::xml::parse(pel).unwrap();
    let line = doc
        .nodes
        .iter()
        .find(|n| n.tag == "initial" && n.self_closed)
        .unwrap()
        .line;
    let add = ops::sync_block_at(pel, line, "action", &["init_it();".to_string()]).unwrap();
    let added = ops::apply(pel, &add).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&added).unwrap()),
        added
    );
    let del = ops::sync_block_at(&added, line, "action", &["".to_string()]).unwrap();
    assert_eq!(ops::apply(&added, &del).unwrap().text, pel);
}

#[test]
fn v1_add_state_class_attribute_rename_class() {
    let text = include_str!("fixtures/models/toaster.qmodel");
    // add top-level state (appended after last state subtree, tree order kept)
    let e = ops::add_state(text, None, None, "idle2").unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let probs = qmodel_core::check(&out);
    assert!(
        !probs.iter().any(|p| p.msg.contains("tree order")),
        "{:?}",
        probs
    );
    // add child state under heating
    let e = ops::add_state(text, None, Some("heating"), "warm").unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let probs = qmodel_core::check(&out);
    assert!(
        !probs
            .iter()
            .any(|p| p.msg.contains("tree order") || p.sev == qmodel_core::xml::Severity::Error),
        "{:?}",
        probs
    );
    assert_eq!(
        ops::add_state(text, None, None, "off").unwrap_err().msg,
        "exists: off"
    );
    assert_eq!(
        ops::add_state(text, None, Some("nope"), "x")
            .unwrap_err()
            .msg,
        "no state nope"
    );
    assert_eq!(
        ops::add_state(text, None, None, "bad name")
            .unwrap_err()
            .msg,
        "not a name: bad name"
    );
    // add class to package
    let e = ops::add_class(text, Some("SMs"), "Fresh").unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let probs = qmodel_core::check(&out);
    assert!(probs.is_empty(), "{:?}", probs);
    assert!(ops::add_class(&out, Some("SMs"), "Fresh").is_err());
    // rename class
    let e = ops::rename_class(&out, "ToastOven", "Toaster").unwrap();
    let out_r = ops::apply(&out, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out_r).unwrap()),
        out_r
    );
    assert!(out_r.contains("<class name=\"Toaster\" super=\"QHsm\">"));
    assert!(ops::rename_class(&out_r, "Toaster", "Fresh").is_err());
    // add attribute
    let e = ops::add_attribute(text, Some("ToastOven"), "count", "uint8_t").unwrap();
    let out_attr = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out_attr).unwrap()),
        out_attr
    );
    assert!(
        out_attr.contains("<attribute name=\"count\" type=\"uint8_t\" visibility=\"private\"/>")
    );
    assert!(ops::add_attribute(&out_attr, Some("ToastOven"), "count", "uint8_t").is_err());
    assert_eq!(
        ops::add_attribute(text, Some("ToastOven"), "x", " ")
            .unwrap_err()
            .msg,
        "attribute type is empty"
    );
}

#[test]
fn v1_packages_class_type_and_delete_attribute() {
    let text = include_str!("fixtures/models/toaster.qmodel");
    // multiple top-level packages
    let e = ops::add_package(text, None, "AOs").unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let doc = qmodel_core::xml::parse(&out).unwrap();
    assert_eq!(qmodel_core::xml::kids(&doc, doc.root, "package").len(), 2);
    assert!(
        qmodel_core::xml::kids(&doc, doc.root, "package")
            .iter()
            .any(|&p| qmodel_core::xml::attr(&doc, p, "name") == Some("AOs"))
    );
    assert!(
        ops::add_package(&out, None, "AOs")
            .unwrap_err()
            .msg
            .contains("exists: AOs")
    );
    // nested package under a package
    let e = ops::add_package(&out, Some("SMs"), "Inner").unwrap();
    let out2 = ops::apply(&out, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out2).unwrap()),
        out2
    );
    let doc2 = qmodel_core::xml::parse(&out2).unwrap();
    let sms = doc2
        .nodes
        .iter()
        .position(|n| n.tag == "package" && n.attrs.iter().any(|(k, v)| k == "name" && v == "SMs"))
        .unwrap();
    assert_eq!(qmodel_core::xml::kids(&doc2, sms, "package").len(), 1);
    assert!(ops::add_package(&out2, Some("Nope"), "X").is_err());
    assert_eq!(
        ops::add_package(&out2, None, "bad name").unwrap_err().msg,
        "not a name: bad name"
    );
    // rename package (nested + duplicate sibling rejection)
    let e = ops::rename_package(&out2, "Inner", "InnerRenamed").unwrap();
    let out_rp = ops::apply(&out2, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out_rp).unwrap()),
        out_rp
    );
    assert!(out_rp.contains("<package name=\"InnerRenamed\"/>"));
    assert_eq!(
        ops::rename_package(&out_rp, "AOs", "SMs").unwrap_err().msg,
        "exists: SMs"
    );
    assert_eq!(
        ops::rename_package(&out_rp, "InnerRenamed", "bad name")
            .unwrap_err()
            .msg,
        "not a name: bad name"
    );
    assert_eq!(
        ops::rename_package(&out_rp, "Nope", "X").unwrap_err().msg,
        "no package Nope"
    );
    let out2 = out_rp;
    // nested package under newly added package (self-closing package expansion)
    let e = ops::add_package(&out2, Some("InnerRenamed"), "Deep").unwrap();
    let out3 = ops::apply(&out2, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out3).unwrap()),
        out3
    );
    assert!(
        !qmodel_core::check(&out3)
            .iter()
            .any(|p| p.sev == qmodel_core::xml::Severity::Error)
    );
    // add class no longer writes class super (composition route)
    let e = ops::add_class(&out3, Some("InnerRenamed"), "Custom").unwrap();
    let out4 = ops::apply(&out3, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out4).unwrap()),
        out4
    );
    assert!(out4.contains("<class name=\"Custom\"/>"));
    assert!(!out4.contains("<class name=\"Custom\" super="));
    // delete attribute (including block attribute with <doc>)
    let pc = include_str!("fixtures/models/pelican-choice.qmodel");
    let pdoc = qmodel_core::xml::parse(pc).unwrap();
    let timeout = pdoc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "attribute" && n.attrs.iter().any(|(k, v)| k == "name" && v == "timeout")
        })
        .unwrap();
    let e = ops::delete_attribute(pc, timeout.line).unwrap();
    let pout = ops::apply(pc, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&pout).unwrap()),
        pout
    );
    assert!(!pout.contains("name=\"timeout\""));
    let pdoc = qmodel_core::xml::parse(&pout).unwrap();
    let block_attr = pdoc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "attribute"
                && n.attrs
                    .iter()
                    .any(|(k, v)| k == "name" && v == "CARS_GREEN_MIN_TOUT")
        })
        .unwrap();
    let e = ops::delete_attribute(&pout, block_attr.line).unwrap();
    let pout2 = ops::apply(&pout, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&pout2).unwrap()),
        pout2
    );
    assert!(!pout2.contains("CARS_GREEN_MIN_TOUT"));
    assert!(
        qmodel_core::check(&pout2)
            .iter()
            .all(|p| p.sev != qmodel_core::xml::Severity::Error)
    );
    assert_eq!(
        ops::delete_attribute(&pout2, 1).unwrap_err().msg,
        "select an attribute"
    );
    // model row is the top-level row of the layout
    let lay = qmodel_core::layout::layout(
        &qmodel_core::xml::parse(&pout2).unwrap(),
        &std::collections::HashSet::new(),
        false,
        false,
    );
    assert_eq!(lay.rows[0].kind, qmodel_core::layout::RowKind::Model);
    assert_eq!(lay.rows[0].parts[0].text, "model");
}

#[test]
fn file_editing_and_c_codegen() {
    use qmodel_core::codegen::{Language, generate_files};
    use qmodel_core::xml;
    let base = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="SMs">

<class name="Machine" super="QHsm">

<attribute name="foo" type="uint8_t" visibility="private"/>

<attribute name="hsm_" type="SM_Hsm" visibility="private"/>

<statechart>
    <initial target="s1"/>

<state name="s1">
    <entry><![CDATA[
me->foo = 0U;
    ]]></entry>
    <initial target="s11"/>
    <history type="shallow" target="s11"/>
    <tran trig="A" target="s2"/>
    <tran trig="B">
    <choice>
    <guard><![CDATA[
me->foo != 0U
    ]]></guard>
    <action><![CDATA[
me->foo = 2U;
    ]]></action>
    <choice target="s2">
    <guard><![CDATA[
me->foo == 1U
    ]]></guard>
    </choice>
    <else target="s1"/>
    </choice>
    </tran>
    <tran trig="C">
    <action><![CDATA[
me->foo++;
    ]]></action>
    </tran>
    <tran trig="H" target="s1" via="history"/>
</state>

<state name="s11" super="s1"/>

<state name="s2" super="s1"/>

</statechart>
</class>
</package>

</model>
"#;
    // add folder + two template files + folder marker
    let base = xml::write(&xml::parse(base).unwrap());
    let e = ops::add_folder(&base, "src").unwrap();
    let t1 = ops::apply(&base, &e).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&t1).unwrap()), t1);
    let hdr: Vec<String> = vec![
        "#ifndef MACHINE_H_".into(),
        "#define MACHINE_H_".into(),
        "$declare${SMs::Machine}".into(),
        "#endif".into(),
    ];
    let e = ops::add_file(&t1, "src/machine.h", &hdr).unwrap();
    let t2 = ops::apply(&t1, &e).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&t2).unwrap()), t2);
    let src: Vec<String> = vec![
        "#include \"machine.h\"".into(),
        "$define${SMs::Machine}".into(),
    ];
    let e = ops::add_file(&t2, "src/machine.c", &src).unwrap();
    let t3 = ops::apply(&t2, &e).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&t3).unwrap()), t3);
    // folder marker layout label + rename + text update + delete
    let doc = xml::parse(&t3).unwrap();
    let lay = qmodel_core::layout::layout(&doc, &std::collections::HashSet::new(), false, false);
    let folder_row = lay
        .rows
        .iter()
        .find(|r| r.kind == qmodel_core::layout::RowKind::Folder)
        .expect("folder row");
    assert_eq!(folder_row.parts[0].text, "src/");
    assert_eq!(folder_row.depth, 1);
    let hdr_row = lay
        .rows
        .iter()
        .find(|r| r.kind == qmodel_core::layout::RowKind::File && r.parts[0].text == "machine.h")
        .expect("machine.h row");
    assert_eq!(hdr_row.depth, 2);
    let src_row = lay
        .rows
        .iter()
        .find(|r| r.kind == qmodel_core::layout::RowKind::File && r.parts[0].text == "machine.c")
        .expect("machine.c row");
    assert_eq!(src_row.depth, 2);
    // files without explicit folder marker get a synthetic folder row
    let pel = include_str!("fixtures/models/pelican.qmodel");
    let pdoc = qmodel_core::xml::parse(pel).unwrap();
    let play = qmodel_core::layout::layout(&pdoc, &std::collections::HashSet::new(), false, false);
    let syn = play
        .rows
        .iter()
        .find(|r| r.kind == qmodel_core::layout::RowKind::Folder)
        .expect("synthetic folder");
    assert_eq!(syn.key, "folder:src/");
    assert!(
        play.rows
            .iter()
            .any(|r| r.kind == qmodel_core::layout::RowKind::File
                && r.parts[0].text == "pelican.c"
                && r.depth == 2)
    );
    // relative paths with ../ are allowed (resolved against the model file directory by the app)
    let e = ops::add_file(&t3, "../../gen/out.c", &["// up".to_string()]).unwrap();
    let t3u = ops::apply(&t3, &e).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&t3u).unwrap()), t3u);
    let e = ops::delete_file(
        &t3u,
        xml::parse(&t3u)
            .unwrap()
            .nodes
            .iter()
            .find(|n| {
                n.tag == "file"
                    && n.attrs
                        .iter()
                        .any(|(k, v)| k == "path" && v == "../../gen/out.c")
            })
            .unwrap()
            .line,
    )
    .unwrap();
    let t3u2 = ops::apply(&t3u, &e).unwrap().text;
    assert_eq!(t3u2, t3);
    assert!(ops::add_file(&t3, "/abs.c", &[]).is_err());
    let folder_line = doc
        .nodes
        .iter()
        .find(|n| n.tag == "file" && n.attrs.iter().any(|(k, v)| k == "path" && v == "src/"))
        .unwrap()
        .line;
    let e = ops::rename_file(&t3, folder_line, "source/").unwrap();
    let t4 = ops::apply(&t3, &e).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&t4).unwrap()), t4);
    let hdr_line = doc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "file"
                && n.attrs
                    .iter()
                    .any(|(k, v)| k == "path" && v == "src/machine.h")
        })
        .unwrap()
        .line;
    let e = ops::delete_file(&t3, hdr_line).unwrap();
    let t5 = ops::apply(&t3, &e).unwrap().text;
    assert!(!t5.contains("src/machine.h"));
    assert_eq!(xml::write(&xml::parse(&t5).unwrap()), t5);
    // update file text via set_block_at
    let file_line = doc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "file"
                && n.attrs
                    .iter()
                    .any(|(k, v)| k == "path" && v == "src/machine.h")
        })
        .unwrap()
        .line;
    let e = ops::set_block_at(
        &t3,
        file_line,
        "text",
        &[
            "// edited".to_string(),
            "$declare${SMs::Machine}".to_string(),
        ],
    )
    .unwrap();
    let t6 = ops::apply(&t3, &e).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&t6).unwrap()), t6);
    assert!(t6.contains("// edited"));

    // code generation (C)
    let files = generate_files(&t3, Language::C).unwrap();
    assert_eq!(files.len(), 2);
    let h = files.iter().find(|f| f.path == "src/machine.h").unwrap();
    let c = files.iter().find(|f| f.path == "src/machine.c").unwrap();
    assert!(
        h.content
            .contains("static SM_HsmState SM_HSM_ROM Machine_s1;")
    );
    assert!(
        h.content
            .contains("static SM_HsmState SM_HSM_ROM Machine_s11;")
    );
    assert!(
        h.content
            .contains("static SM_HsmState SM_HSM_ROM Machine_s2;")
    );
    assert!(!h.content.contains("enum MachineSig"));
    assert!(h.content.contains("typedef struct Machine {"));
    assert!(h.content.contains("uint8_t foo;"));
    assert!(h.content.contains("SM_StatePtr hist_s1;"));
    assert!(
        h.content
            .contains("static SM_StatePtr Machine_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT;")
    );
    assert!(
        h.content
            .contains("static SM_StatePtr Machine_s1_init_(SM_Hsm * const hsm) SM_HSM_RETT;")
    );
    assert!(
        h.content
            .contains("static void Machine_s1_entry_(SM_Hsm * const hsm) SM_HSM_RETT;")
    );
    assert!(h.content.contains("static SM_RetState Machine_s1_(SM_Hsm * const hsm, MachineEvt const * const e) SM_HSM_RETT;"));
    assert!(!h.content.contains("SM_Hsm sm_hsm_"));
    assert!(!c.content.contains("enum MachineSig"));
    assert!(!c.content.contains("typedef struct"));
    assert!(
        c.content
            .contains("static SM_HsmState SM_HSM_ROM Machine_s1 =")
    );
    assert!(
        c.content
            .contains("static SM_StatePtr Machine_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT {")
    );
    assert!(c.content.contains("static SM_RetState Machine_s1_(SM_Hsm * const hsm, MachineEvt const * const e) SM_HSM_RETT {"));
    assert!(!c.content.contains("sm_hsm_"));
    assert!(!c.content.contains("sm_me"));
    assert!(c.content.contains("return _SM_TRAN(&Machine_s2);"));
    assert!(c.content.contains("switch (e->sig)"));
    assert!(c.content.contains("return _SM_HIST(me->hist_s1);"));
    assert!(c.content.contains("me->foo != 0U"));
    assert!(c.content.contains("} else {"));
    assert!(c.content.contains("return _SM_SUPER();"));
    // codegen only emits state-machine content: no compile/runtime glue
    assert!(!h.content.contains("#include"));
    assert!(!h.content.contains("container_of"));
    assert!(!h.content.contains("VC_Handler"));
    assert!(!c.content.contains("sm_hsm.h"));
    assert!(!c.content.contains("container_of(ptr_"));
    assert!(!c.content.contains("Machine_inst"));
    assert!(!c.content.contains("Machine_ctor"));
    assert!(!c.content.contains("Machine_init("));
    assert!(!c.content.contains("Machine_dispatch("));
    assert!(!c.content.contains("Machine_s2_entry_"));
    assert!(!c.content.contains("Machine_s2_exit_"));
    assert!(!c.content.contains("Machine_s11_entry_"));
    // file template handwritten content is kept
    assert!(h.content.starts_with("#ifndef MACHINE_H_"));
    assert!(c.content.starts_with("#include \"machine.h\""));
    // Rust target (structure only; the C test model uses C-style actions)
    let rf = generate_files(&t3, Language::Rust).unwrap();
    assert_eq!(rf.len(), 2);
    let rh = rf.iter().find(|f| f.path == "src/machine.h").unwrap();
    let rc = rf.iter().find(|f| f.path == "src/machine.c").unwrap();
    assert!(rh.content.contains("pub struct Machine {"));
    assert!(rh.content.contains("foo: uint8_t,"));
    assert!(rh.content.contains("hist_s1: Option<StateRef<Machine>>,"));
    assert!(!rh.content.contains("MachineCtx"));
    assert!(!rh.content.contains("hsm: Hsm<"));
    assert!(!rh.content.contains("ao_ctx:"));
    assert!(rc.content.contains("impl HsmTrait for Machine {"));
    assert!(rc.content.contains("type Event = MachineEvt;"));
    assert!(
        rc.content
            .contains("fn top_initial(me: &mut Self) -> StateRef<Self> {")
    );
    assert!(rc.content.contains("me.hist_s1 = Some(&Machine_s11);"));
    assert!(
        rc.content
            .contains("static Machine_s1: SM_State<Machine> = SM_State {")
    );
    assert!(rc.content.contains("handler: Machine_s1_,"));
    assert!(rc.content.contains(
        "fn Machine_s1_(me: &mut Machine, event: &MachineEvt) -> HsmStateRet<Machine> {"
    ));
    assert!(!rc.content.contains("MachineCtx"));
    assert!(rc.content.contains("MachineEvt::B_SIG => {"));
    assert!(
        rc.content
            .contains("HsmStateRet::SM_TRANSITION(&Machine_s2)")
    );
    assert!(
        rc.content
            .contains("HsmStateRet::SM_HISTORY(me.hist_s1.unwrap())")
    );
    assert!(rc.content.contains("HsmStateRet::SM_SUPER"));
    assert!(
        rc.content
            .contains("me.hist_s1 = Some(child_state(curr, &Machine_s1));")
    );
    assert_eq!(Language::all().len(), 2);
    // unresolved reference error includes file path
    let bad: Vec<String> = vec!["$declare${Nope::Ghost}".into()];
    let e = ops::add_file(&t3, "bad.h", &bad).unwrap();
    let tbad = ops::apply(&t3, &e).unwrap().text;
    let err = generate_files(&tbad, Language::C).unwrap_err();
    assert!(err.contains("bad.h") && err.contains("no class Nope::Ghost"));
    // branch rule: no else -> return _SM_SUPER(); explicit else -> no fallback super
    let cm = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">
<package name="P">
<class name="C" super="QHsm">
<attribute name="hsm_" type="SM_Hsm" visibility="private"/>
<statechart>
<initial target="a"/>
<state name="a">
<tran trig="X">
<choice target="b"><guard>g()</guard></choice>
<else/>
</tran>
<tran trig="Y">
<choice target="b"><guard>h()</guard></choice>
</tran>
</state>
<state name="b"/>
</statechart>
</class>
</package>
<file path="c.c"><text><![CDATA[
$define${P::C}
]]></text></file>
</model>"#;
    let cf = generate_files(cm, Language::C).unwrap();
    let cc = &cf[0].content;
    assert!(cc.contains("static SM_HsmState SM_HSM_ROM C_a = {"));
    let xs = cc.find("case X_SIG:").unwrap();
    let xe = xs + cc[xs..].find("case Y_SIG:").unwrap();
    let xblk = &cc[xs..xe];
    assert!(xblk.contains("} else {"), "{}", xblk);
    assert!(xblk.contains("return _SM_HANDLED();"), "{}", xblk);
    assert!(
        !xblk.contains("return _SM_SUPER();"),
        "explicit else must not fallback super: {}",
        xblk
    );
    let ys = cc.find("case Y_SIG:").unwrap();
    let ye = ys + cc[ys..].find("default:").unwrap();
    let yblk = &cc[ys..ye];
    assert!(yblk.contains("return _SM_TRAN(&C_b);"), "{}", yblk);
    assert!(yblk.contains("return _SM_SUPER();"), "{}", yblk);
    assert!(!yblk.contains("} else {"), "{}", yblk);
    // only the directive token is replaced; surrounding handwritten text/whitespace stays verbatim
    let wm = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">
<package name="P">
<class name="C" super="QHsm">
<attribute name="hsm_" type="SM_Hsm" visibility="private"/>
<statechart>
<initial target="a"/>
<state name="a"/>
</statechart>
</class>
</package>
<file path="out.c"><text><![CDATA[
BEFORE
$declare${P::C}


void f(void) {
}

$define${P::C}
AFTER
]]></text></file>
</model>"#;
    let wf = generate_files(wm, Language::C).unwrap();
    let wc = &wf[0].content;
    assert!(wc.starts_with("BEFORE\ntypedef struct C {"), "{:?}", wc);
    assert!(wc.contains("CEvt const * const e) SM_HSM_RETT;\n\n\nvoid f(void) {\n}\n\nstatic SM_HsmState SM_HSM_ROM C_a = {"), "{:?}", wc);
    assert!(wc.ends_with("}\nAFTER"), "{:?}", wc);
    // split primitives: _ao handles struct declaration/definition; _sm handles state machine
    let sm = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">
<package name="P">
<class name="C" super="QHsm">
<attribute name="hsm_" type="SM_Hsm" visibility="private"/>
<attribute name="foo" type="uint8_t" visibility="private"/>
<statechart evt="SST_Evt">
<initial target="s1"/>
<state name="s1">
<history type="shallow" target="s1"/>
<tran trig="A" target="s1"/>
</state>
</statechart>
</class>
</package>
<file path="split.c"><text><![CDATA[
AO_DECL_BEGIN
$declare_ao${P::C}
AO_DECL_END
AO_DEF_BEGIN
$define_ao${P::C}
AO_DEF_END
SM_DECL_BEGIN
$declare_sm${P::C}
SM_DECL_END
SM_DEF_BEGIN
$define_sm${P::C}
SM_DEF_END
]]></text></file>
</model>"#;
    let sf = generate_files(sm, Language::C).unwrap();
    let sc = &sf[0].content;
    let ao_decl = &sc[sc.find("AO_DECL_BEGIN").unwrap()..sc.find("AO_DECL_END").unwrap()];
    assert!(
        ao_decl.contains(
            "typedef struct C {\n    SM_Hsm hsm_;\n    uint8_t foo;\n    SM_StatePtr hist_s1;\n} C;"
        ),
        "{}",
        ao_decl
    );
    assert!(!ao_decl.contains("SM_HsmState"), "{}", ao_decl);
    let ao_def = &sc[sc.find("AO_DEF_BEGIN").unwrap()..sc.find("AO_DEF_END").unwrap()];
    assert!(!ao_def.contains("struct C"), "{}", ao_def);
    assert!(!ao_def.contains("typedef"), "{}", ao_def);
    let sm_decl = &sc[sc.find("SM_DECL_BEGIN").unwrap()..sc.find("SM_DECL_END").unwrap()];
    assert!(
        sm_decl.contains("static SM_HsmState SM_HSM_ROM C_s1;"),
        "{}",
        sm_decl
    );
    assert!(
        sm_decl.contains("static SM_StatePtr C_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT;"),
        "{}",
        sm_decl
    );
    assert!(
        sm_decl.contains(
            "static SM_RetState C_s1_(SM_Hsm * const hsm, SST_Evt const * const e) SM_HSM_RETT;"
        ),
        "{}",
        sm_decl
    );
    assert!(!sm_decl.contains("struct C"), "{}", sm_decl);
    assert!(!sm_decl.contains("uint8_t foo"), "{}", sm_decl);
    let sm_def = &sc[sc.find("SM_DEF_BEGIN").unwrap()..sc.find("SM_DEF_END").unwrap()];
    assert!(
        sm_def.contains("static SM_HsmState SM_HSM_ROM C_s1 = {"),
        "{}",
        sm_def
    );
    assert!(
        sm_def.contains("static SM_StatePtr C_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT {"),
        "{}",
        sm_def
    );
    assert!(sm_def.contains("switch (e->sig)"), "{}", sm_def);
    assert!(sm_def.contains("SST_Evt const * const e"), "{}", sm_def);
    assert!(!sm_def.contains("typedef struct"), "{}", sm_def);
    assert!(!sm_def.contains("uint8_t foo"), "{}", sm_def);
}

#[test]
fn move_attribute_swap() {
    let text = include_str!("fixtures/models/pelican-choice.qmodel");
    let doc = qmodel_core::xml::parse(text).unwrap();
    let timeout_line = doc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "attribute" && n.attrs.iter().any(|(k, v)| k == "name" && v == "timeout")
        })
        .unwrap()
        .line;
    let e = ops::move_attribute(text, timeout_line, 1).unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    let a = out.find("flashCtr").unwrap();
    let b = out.find("name=\"timeout\"").unwrap();
    let c = out.find("CARS_GREEN_MIN_TOUT").unwrap();
    assert!(a < b && b < c, "{}", out);
    let doc2 = qmodel_core::xml::parse(&out).unwrap();
    let timeout_line2 = doc2
        .nodes
        .iter()
        .find(|n| {
            n.tag == "attribute" && n.attrs.iter().any(|(k, v)| k == "name" && v == "timeout")
        })
        .unwrap()
        .line;
    let e2 = ops::move_attribute(&out, timeout_line2, -1).unwrap();
    let out2 = ops::apply(&out, &e2).unwrap().text;
    assert_eq!(out2, text);
    assert_eq!(
        ops::move_attribute(text, timeout_line, -1).unwrap_err().msg,
        "no attribute to swap with"
    );
    let last_line = doc
        .nodes
        .iter()
        .find(|n| {
            n.tag == "attribute"
                && n.attrs
                    .iter()
                    .any(|(k, v)| k == "name" && v == "CARS_GREEN_MIN_TOUT")
        })
        .unwrap()
        .line;
    assert_eq!(
        ops::move_attribute(text, last_line, 1).unwrap_err().msg,
        "no attribute to swap with"
    );
}

#[test]
fn add_initial_transition() {
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C">

<statechart>
    <initial target="a"/>

<state name="a">
    <entry><![CDATA[
x();
    ]]></entry>
</state>

<state name="b" super="a"/>
<state name="c" super="a"/>
<state name="d" super="b"/>
<state name="e"/>
<state name="f" super="e"/>

</statechart>
</class>
</package>

</model>
"#;
    let text_owned = qmodel_core::xml::write(&qmodel_core::xml::parse(raw).unwrap());
    let text = text_owned.as_str();
    let e = ops::add_initial(text, None, "a", "d").unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    assert!(out.contains("    <initial target=\"d\"/>"), "{}", out);
    assert!(out.find("<initial target=\"d\"/>").unwrap() > out.find("x();").unwrap());
    assert_eq!(
        ops::add_initial(&out, None, "a", "c").unwrap_err().msg,
        "a already has an initial transition"
    );
    assert!(ops::add_initial(text, None, "b", "a").is_err());
    assert!(ops::add_initial(text, None, "b", "b").is_err());
    assert_eq!(
        ops::add_initial(text, None, "a", "zz").unwrap_err().msg,
        "no state zz"
    );
    // self-closing state expanded when adding initial
    let e2 = ops::add_initial(text, None, "e", "f").unwrap();
    let out2 = ops::apply(text, &e2).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out2).unwrap()),
        out2
    );
    assert!(
        out2.contains("<state name=\"e\">\n    <initial target=\"f\"/>\n</state>"),
        "{}",
        out2
    );
}

#[test]
fn add_top_initial_when_missing() {
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C">

<statechart>

<state name="a"/>

<state name="b"/>

</statechart>
</class>
</package>

</model>
"#;
    let text = qmodel_core::xml::write(&qmodel_core::xml::parse(raw).unwrap());
    let text = text.as_str();
    let e = ops::add_top_initial(text, None, "a").unwrap();
    let out = ops::apply(text, &e).unwrap().text;
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out).unwrap()),
        out
    );
    assert!(
        out.contains("<initial target=\"a\"/>\n\n<state name=\"a\"/>"),
        "{}",
        out
    );
    assert_eq!(
        ops::add_top_initial(&out, None, "b").unwrap_err().msg,
        "statechart already has an initial transition"
    );
    assert!(ops::add_top_initial(text, None, "zz").is_err());
}

#[test]
fn sync_operation_code_block_roundtrip() {
    use qmodel_core::xml;
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C">

<operation name="foo" type="void" visibility="public"/>

</class>
</package>

</model>
"#;
    let text = xml::write(&xml::parse(raw).unwrap());
    let line = text
        .lines()
        .position(|l| l.contains(r#"<operation name="foo""#))
        .unwrap()
        + 1;
    let edits = ops::sync_block_at(&text, line, "code", &["return;".to_string()]).unwrap();
    let out = ops::apply(&text, &edits).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&out).unwrap()), out);
    assert!(out.contains("return;"), "{}", out);
    assert!(out.contains("<code><![CDATA["), "{}", out);
    assert!(
        qmodel_core::check::check(&out)
            .iter()
            .all(|p| p.sev != xml::Severity::Error)
    );
    let line = out
        .lines()
        .position(|l| l.contains(r#"<operation name="foo""#))
        .unwrap()
        + 1;
    let edits = ops::sync_block_at(&out, line, "code", &["x();".to_string()]).unwrap();
    let out2 = ops::apply(&out, &edits).unwrap().text;
    assert!(
        out2.contains("x();") && !out2.contains("return;"),
        "{}",
        out2
    );
    let line = out2
        .lines()
        .position(|l| l.contains(r#"<operation name="foo""#))
        .unwrap()
        + 1;
    let edits = ops::sync_block_at(&out2, line, "code", &[]).unwrap();
    let out3 = ops::apply(&out2, &edits).unwrap().text;
    assert_eq!(xml::write(&xml::parse(&out3).unwrap()), out3);
    assert!(!out3.contains("<code>"), "{}", out3);
    assert!(
        out3.contains(r#"<operation name="foo" type="void" visibility="public"/>"#),
        "{}",
        out3
    );
}

#[test]
fn nested_top_initial_target_codegen() {
    use qmodel_core::codegen::{Language, generate_files};
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C" super="QHsm">

<attribute name="hsm_" type="SM_Hsm" visibility="private"/>

<statechart>
    <initial target="s11"/>

<state name="s1">
    <initial target="s11"/>
</state>

<state name="s11" super="s1"/>

</statechart>
</class>
</package>

<file path="out.txt"><text><![CDATA[
$define_sm${P::C}
]]></text></file>
</model>
"#;
    let text = qmodel_core::xml::write(&qmodel_core::xml::parse(raw).unwrap());
    assert!(
        qmodel_core::check::check(&text)
            .iter()
            .all(|p| p.sev != qmodel_core::xml::Severity::Error),
        "nested top initial model must be valid: {:?}",
        qmodel_core::check::check(&text)
    );
    let files_c = generate_files(&text, Language::C).unwrap();
    let c = &files_c[0].content;
    assert!(c.contains("return _SM_INIT(&C_s11);"), "{}", c);
    assert!(
        c.contains("    (SM_StatePtr)&C_s1, // super"),
        "nested parent link missing in C: {}",
        c
    );
    let files_r = generate_files(&text, Language::Rust).unwrap();
    let r = &files_r[0].content;
    assert!(
        r.contains(
            "        &C_s11
    }"
        ),
        "{}",
        r
    );
    assert!(
        r.contains("parent: Some(&C_s1),"),
        "nested parent link missing in Rust: {}",
        r
    );
}

#[test]
fn prologue_prelude_generation() {
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C">

<attribute name="hsm_" type="SM_Hsm" visibility="private"/>

<attribute name="foo" type="uint8_t" visibility="private"/>

<statechart>
    <initial target="s1">
    <action><![CDATA[
C * const me = container_of(hsm, C, hsm_);
me->foo = 0U;
    ]]></action>
    </initial>

<state name="s1">
    <prologue><![CDATA[
(void)hsm;
    ]]></prologue>
    <entry><![CDATA[
me->foo = 1U;
    ]]></entry>
    <tran trig="A" target="s1"/>
</state>

</statechart>
</class>
</package>

<file path="c.c"><text><![CDATA[
$define_sm${P::C}
]]></text></file>

</model>
"#;
    let canon = qmodel_core::xml::write(&qmodel_core::xml::parse(text).unwrap());
    let files =
        qmodel_core::codegen::generate_files(&canon, qmodel_core::codegen::Language::C).unwrap();
    let c = &files[0].content;
    assert!(c.contains("static SM_StatePtr C_TOP_initial_(SM_Hsm * const hsm) SM_HSM_RETT {\n    C * const me = container_of(hsm, C, hsm_);\n    me->foo = 0U;\n"), "{}", c);
    // no auto container_of: a model without one in initial action must not get one
    let no_cont = text.replace(
        "C * const me = container_of(hsm, C, hsm_);
",
        "",
    );
    let canon_nc = qmodel_core::xml::write(&qmodel_core::xml::parse(&no_cont).unwrap());
    let ncf =
        qmodel_core::codegen::generate_files(&canon_nc, qmodel_core::codegen::Language::C).unwrap();
    assert!(
        !ncf[0].content.contains("container_of(hsm, C, hsm_)"),
        "auto container_of must be removed: {}",
        ncf[0].content
    );
    assert!(
        c.contains("static void C_s1_entry_(SM_Hsm * const hsm) SM_HSM_RETT {\n    (void)hsm;\n"),
        "{}",
        c
    );
    assert!(c.contains("static SM_RetState C_s1_(SM_Hsm * const hsm, CEvt const * const e) SM_HSM_RETT {\n    (void)hsm;\n    switch (e->sig) {"), "{}", c);
    assert!(
        !c.contains("(void)me;"),
        "no auto unused suppression: {}",
        c
    );
    let e2 = ops::sync_state_block(&canon, None, "s1", "prologue", &[String::new()]).unwrap();
    let out2 = ops::apply(&canon, &e2).unwrap().text;
    assert!(!out2.contains("(void)hsm;"), "{}", out2);
    assert_eq!(
        qmodel_core::xml::write(&qmodel_core::xml::parse(&out2).unwrap()),
        out2
    );
}

#[test]
fn rust_codegen_syntax() {
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="Machine">

<attribute name="foo" type="bool" visibility="private"/>

<statechart evt="Signal">
<initial target="a"/>
<state name="a">
<tran trig="X, Y" target="b"/>
<tran trig="Z">
<choice target="b">
<guard><![CDATA[
me.foo
]]></guard>
<action><![CDATA[
me.foo = false;
]]></action>
</choice>
<choice target="b">
<guard><![CDATA[
me.foo
]]></guard>
</choice>
<else/>
</tran>
<tran trig="W">
<choice target="b">
<guard><![CDATA[
me.foo
]]></guard>
</choice>
</tran>
</state>
<state name="b">
<tran trig="CATCH_ALL"/>
</state>
</statechart>
</class>
</package>

<file path="model.rs"><text><![CDATA[
$declare_ao${P::Machine}

$declare_sm${P::Machine}

$define_sm${P::Machine}
]]></text></file>

</model>
"#;
    let canon = qmodel_core::xml::write(&qmodel_core::xml::parse(text).unwrap());
    let files =
        qmodel_core::codegen::generate_files(&canon, qmodel_core::codegen::Language::Rust).unwrap();
    let c = &files[0].content;
    assert!(c.contains("pub struct Machine {"));
    assert!(!c.contains("MachineCtx"));
    assert!(c.contains("foo: bool,"));
    assert!(!c.contains("hsm: Hsm<"));
    assert!(c.contains("impl HsmTrait for Machine {"));
    assert!(c.contains("type Event = Signal;"));
    assert!(c.contains("Signal::X_SIG | Signal::Y_SIG => {"));
    assert!(c.contains("if me.foo {"));
    assert!(c.contains("} else if me.foo {"));
    assert!(c.contains("} else {"));
    assert!(c.contains("HsmStateRet::SM_TRANSITION(&Machine_b)"));
    assert!(c.contains("HsmStateRet::SM_HANDLED"));
    assert!(c.contains("Signal::W_SIG => {\n            if me.foo {\n                return HsmStateRet::SM_TRANSITION(&Machine_b);\n            }\n            return HsmStateRet::SM_SUPER;\n        }"), "{}", c);
    assert!(c.contains("static Machine_a: SM_State<Machine> = SM_State {"));
    assert!(c.contains("handler: Machine_a_,"));
    assert!(
        c.contains("fn Machine_a_(me: &mut Machine, event: &Signal) -> HsmStateRet<Machine> {")
    );
    assert!(c.contains("_ => HsmStateRet::SM_SUPER,"));
}

#[test]
fn add_delete_packages_classes_members_to_empty() {
    use qmodel_core::xml;
    fn apply_checked(text: &str, edits: Vec<ops::Edit>) -> String {
        let out = ops::apply(text, &edits).unwrap().text;
        assert_eq!(xml::write(&xml::parse(&out).unwrap()), out);
        let probs = qmodel_core::check(&out);
        assert!(
            probs
                .iter()
                .all(|p| p.sev != qmodel_core::xml::Severity::Error),
            "{:?}",
            probs
        );
        out
    }
    fn line_of(doc: &xml::Doc, tag: &str, name: &str) -> usize {
        (0..doc.nodes.len())
            .find(|&i| doc.nodes[i].tag == tag && xml::attr(doc, i, "name") == Some(name))
            .map(|i| doc.nodes[i].line)
            .unwrap()
    }

    let empty = xml::write(
        &xml::parse("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\" framework=\"qpc\"/>\n")
            .unwrap(),
    );
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc">

<package name="P">

<class name="C"/>
</package>

</model>
"#;
    let text = xml::write(&xml::parse(raw).unwrap());
    let c_line = line_of(&xml::parse(&text).unwrap(), "class", "C");
    let text = apply_checked(
        &text,
        ops::add_attribute_at(&text, c_line, "x", "u32").unwrap(),
    );
    let c_line = line_of(&xml::parse(&text).unwrap(), "class", "C");
    let text = apply_checked(
        &text,
        ops::add_operation_at(&text, c_line, "run", "void").unwrap(),
    );
    assert!(text.contains("<attribute name=\"x\" type=\"u32\" visibility=\"private\"/>"));
    assert!(text.contains("<operation name=\"run\" type=\"void\" visibility=\"public\"/>"));

    let op_line = line_of(&xml::parse(&text).unwrap(), "operation", "run");
    let text = apply_checked(&text, ops::delete_operation(&text, op_line).unwrap());
    let attr_line = line_of(&xml::parse(&text).unwrap(), "attribute", "x");
    let text = apply_checked(&text, ops::delete_model_node(&text, attr_line).unwrap());
    assert!(text.contains("<class name=\"C\"/>"));

    let c_line = line_of(&xml::parse(&text).unwrap(), "class", "C");
    let text = apply_checked(&text, ops::delete_model_node(&text, c_line).unwrap());
    assert!(text.contains("<package name=\"P\"/>"));

    let p_line = line_of(&xml::parse(&text).unwrap(), "package", "P");
    let text = apply_checked(
        &text,
        ops::add_package_at(&text, Some(p_line), "Inner").unwrap(),
    );
    let inner_line = line_of(&xml::parse(&text).unwrap(), "package", "Inner");
    let text = apply_checked(&text, ops::add_class_at(&text, inner_line, "D").unwrap());
    assert!(text.contains(r#"<class name="D"/>"#), "{}", text);
    assert!(!text.contains("<statechart>"), "{}", text);
    let d_line = line_of(&xml::parse(&text).unwrap(), "class", "D");
    let text = apply_checked(&text, ops::add_statechart_at(&text, d_line).unwrap());
    assert!(text.contains("<statechart>"), "{}", text);
    assert!(text.contains(r#"<initial target="idle"/>"#), "{}", text);
    assert!(text.contains(r#"<state name="idle"/>"#), "{}", text);
    assert!(
        ops::add_statechart_at(&text, d_line).is_err(),
        "duplicate statechart must fail"
    );
    let sc_line = xml::parse(&text)
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.tag == "statechart")
        .expect("statechart")
        .line;
    let text = apply_checked(&text, ops::delete_model_node(&text, sc_line).unwrap());
    assert!(text.contains(r#"<class name="D"/>"#), "{}", text);
    let p_line = line_of(&xml::parse(&text).unwrap(), "package", "P");
    let text = apply_checked(&text, ops::delete_model_node(&text, p_line).unwrap());
    assert_eq!(text, empty);
}

#[test]
fn class_without_statechart_generates_ao_and_sm_directive_errors() {
    use qmodel_core::codegen::{Language, generate_files};
    use qmodel_core::xml;
    let raw = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">

<package name="P">

<class name="Data">
    <attribute name="x" type="u32"/>
</class>
</package>

<file path="model.rs"><text><![CDATA[
$declare_ao${P::Data}
]]></text></file>
<file path="sm.rs"><text><![CDATA[
$define_sm${P::Data}
]]></text></file>
</model>
"#;
    let text = xml::write(&xml::parse(raw).unwrap());
    assert!(
        qmodel_core::check(&text)
            .iter()
            .all(|p| p.sev != xml::Severity::Error)
    );
    let files = generate_files(&text, Language::Rust).unwrap_err();
    assert!(files.contains("has no statechart"), "{}", files);
    let ao_only = text.replace("$define_sm${P::Data}", "");
    let files = generate_files(&ao_only, Language::Rust).unwrap();
    assert!(
        files[0].content.contains("pub struct Data {"),
        "{}",
        files[0].content
    );
    assert!(files[0].content.contains("x: u32,"), "{}", files[0].content);
    let c = generate_files(&ao_only, Language::C).unwrap();
    assert!(
        c[0].content.contains("typedef struct Data {"),
        "{}",
        c[0].content
    );
}
