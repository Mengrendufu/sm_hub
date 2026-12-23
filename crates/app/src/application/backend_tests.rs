use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::application::backend_runtime::CommandRouter;
use crate::application::contracts::{
    Command, NodeId, OutlineRow, PendingEdit, RenderProjection, RenderSubjectId,
    SelectionOrigin,
};
use crate::application::file_monitor::FileStatus;
use crate::application::model_editing::ModelEditKind;
use crate::application::model_file_store::ModelFileStore;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

fn temp_path(ext: &str) -> PathBuf {
    let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("sm_hub_backend_{}_{id}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!("model.{ext}"))
}

fn cleanup(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir_all(parent);
    }
}

fn write_fixture(path: &Path, text: &str) {
    ModelFileStore::new()
        .write_atomic(path, text.as_bytes())
        .unwrap();
}

fn read_fixture(path: &Path) -> String {
    String::from_utf8(ModelFileStore::new().read_model(path).unwrap()).unwrap()
}

fn find_row<'a>(rows: &'a [OutlineRow], label: &str) -> Option<&'a OutlineRow> {
    for row in rows {
        if row.label == label {
            return Some(row);
        }
        if let Some(found) = find_row(&row.children, label) {
            return Some(found);
        }
    }
    None
}

fn model_text() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<attribute name="mode" type="u8"/>
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle">
<tran trig="START" target="running"/>
</state>
<state name="running"/>
</statechart>
</class>
</package>
<package name="Other"/>
</model>
"#
}

fn open_qmodel(path: &Path, text: &str) -> CommandRouter {
    write_fixture(path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();
    router
}

#[test]
fn node_id_stable_across_rename_cdata_move_and_undo() {
    let path = temp_path("qmodel");
    let mut router = open_qmodel(&path, model_text());

    let attribute_id = find_row(&router.display_projection().outline, "mode")
        .unwrap()
        .id;
    let class_id = find_row(&router.display_projection().outline, "Flow")
        .unwrap()
        .id;
    let statechart_id = find_row(&router.display_projection().outline, "SM")
        .unwrap()
        .id;
    let demo_id = find_row(&router.display_projection().outline, "Demo")
        .unwrap()
        .id;
    let other_id = find_row(&router.display_projection().outline, "Other")
        .unwrap()
        .id;

    router
        .dispatch(Command::SelectNode {
            node: attribute_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();

    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Attribute("name"),
            value: "renamed".into(),
        })
        .unwrap();
    let outline = router.display_projection().outline;
    assert_eq!(find_row(&outline, "renamed").unwrap().id, attribute_id);
    assert_eq!(find_row(&outline, "Flow").unwrap().id, class_id);
    assert_eq!(find_row(&outline, "SM").unwrap().id, statechart_id);
    assert_eq!(router.edit_projection().selected, Some(attribute_id));
    assert!(router.edit_projection().field_error.is_none());

    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Block("doc"),
            value: "Docs line".into(),
        })
        .unwrap();
    let outline = router.display_projection().outline;
    assert_eq!(find_row(&outline, "renamed").unwrap().id, attribute_id);
    assert!(router.edit_projection().source_text.contains("Docs line"));
    assert_eq!(router.edit_projection().selected, Some(attribute_id));

    router
        .dispatch(Command::MoveNode {
            node: demo_id,
            delta: 1,
        })
        .unwrap();
    let outline = router.display_projection().outline;
    let root = &outline[0];
    assert_eq!(root.children[0].id, other_id);
    assert_eq!(root.children[1].id, demo_id);
    assert_eq!(
        find_row(&root.children[1].children, "Flow").unwrap().id,
        class_id
    );
    assert_eq!(
        find_row(&root.children[1].children, "Flow").unwrap().children[0].id,
        attribute_id
    );

    // Undo move, CDATA edit, rename: single-step restores with catalog snapshots.
    router.dispatch(Command::Undo).unwrap();
    let outline = router.display_projection().outline;
    assert_eq!(outline[0].children[0].id, demo_id);
    assert_eq!(outline[0].children[1].id, other_id);
    assert_eq!(
        find_row(&outline, "renamed").unwrap().id,
        attribute_id
    );
    assert!(router.edit_projection().source_text.contains("Docs line"));

    router.dispatch(Command::Undo).unwrap();
    assert!(!router.edit_projection().source_text.contains("Docs line"));
    let outline = router.display_projection().outline;
    assert_eq!(find_row(&outline, "renamed").unwrap().id, attribute_id);

    router.dispatch(Command::Undo).unwrap();
    assert!(router.edit_projection().source_text.contains("name=\"mode\""));
    let outline = router.display_projection().outline;
    assert_eq!(find_row(&outline, "mode").unwrap().id, attribute_id);
    assert!(!router.display_projection().dirty);
    assert_eq!(router.edit_projection().selected, Some(attribute_id));

    router.dispatch(Command::Redo).unwrap();
    assert!(router.edit_projection().source_text.contains("name=\"renamed\""));
    assert_eq!(
        find_row(&router.display_projection().outline, "renamed")
            .unwrap()
            .id,
        attribute_id
    );

    cleanup(&path);
}

#[test]
fn select_node_and_render_subject_semantics() {
    let path = temp_path("qmodel");
    let mut router = open_qmodel(&path, model_text());
    let outline = router.display_projection().outline;
    let class_id = find_row(&outline, "Flow").unwrap().id;
    let statechart_id = find_row(&outline, "SM").unwrap().id;
    let package_id = find_row(&outline, "Demo").unwrap().id;

    assert!(router.shell_projection().windows.is_empty());
    assert_eq!(router.display_projection().selection.selected, None);

    // Non-statechart qmodel outline selection does not open a window.
    router
        .dispatch(Command::SelectNode {
            node: class_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, Some(class_id));
    assert_eq!(selection.outline, Some(class_id));
    assert_eq!(selection.render, None);
    assert!(router.shell_projection().windows.is_empty());

    // Statechart outline selection opens/retargets the single render window.
    router
        .dispatch(Command::SelectNode {
            node: statechart_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 1);
    let window = shell.windows[0].clone();
    assert_eq!(window.subject, RenderSubjectId(statechart_id));
    assert_eq!(window.title, "Flow");
    assert_eq!(window.bounds.width, 440.0);
    assert_eq!(window.bounds.height, 320.0);
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, Some(statechart_id));
    assert_eq!(selection.outline, Some(statechart_id));
    assert_eq!(selection.render, Some(statechart_id));

    let projection = router.render_projection(window.id, &HashSet::new());
    let RenderProjection::Statechart {
        node_ids,
        selected,
        layout,
        ..
    } = projection
    else {
        panic!("expected statechart projection");
    };
    assert_eq!(selected, Some(statechart_id));
    assert!(!layout.rows.is_empty());
    let statechart_row = layout
        .rows
        .iter()
        .find(|row| row.kind == crate::application::model_layout::QModelRowKind::Statechart)
        .expect("statechart row");
    assert_eq!(node_ids[statechart_row.node], statechart_id);
    assert!(node_ids.iter().any(|id| *id == class_id));

    // Render-origin selection sets selected+render and nearest owning outline node.
    let state_row = layout
        .rows
        .iter()
        .find(|row| row.kind == crate::application::model_layout::QModelRowKind::State)
        .expect("state row");
    let state_node_id = node_ids[state_row.node];
    router
        .dispatch(Command::SelectNode {
            node: state_node_id,
            origin: SelectionOrigin::Render,
        })
        .unwrap();
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, Some(state_node_id));
    assert_eq!(selection.render, Some(state_node_id));
    assert_eq!(selection.outline, Some(statechart_id));
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 1);
    assert_eq!(shell.windows[0].subject, RenderSubjectId(statechart_id));
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::Statechart { selected, .. } => {
            assert_eq!(selected, Some(state_node_id))
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    // Outline selection of another non-statechart node preserves render selection.
    router
        .dispatch(Command::SelectNode {
            node: package_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, Some(package_id));
    assert_eq!(selection.outline, Some(package_id));
    assert_eq!(selection.render, Some(state_node_id));
    assert_eq!(router.shell_projection().windows.len(), 1);

    // ClearSelection clears all selection fields but keeps windows.
    router.dispatch(Command::ClearSelection).unwrap();
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, None);
    assert_eq!(selection.outline, None);
    assert_eq!(selection.render, None);
    assert_eq!(router.shell_projection().windows.len(), 1);

    // Window operations preserve WindowManager behavior.
    let bounds = crate::application::contracts::FloatingBounds {
        x: 10.0,
        y: 20.0,
        width: 500.0,
        height: 360.0,
    };
    router
        .dispatch(Command::SetWindowBounds(window.id, bounds))
        .unwrap();
    assert_eq!(router.shell_projection().windows[0].bounds, bounds);
    router
        .dispatch(Command::ToggleWindowMode(window.id))
        .unwrap();
    assert_eq!(
        router.shell_projection().windows[0].mode,
        crate::application::contracts::RenderMode::Source
    );
    router
        .dispatch(Command::ToggleWindowMode(window.id))
        .unwrap();
    assert_eq!(
        router.shell_projection().windows[0].mode,
        crate::application::contracts::RenderMode::Diagram
    );
    router
        .dispatch(Command::CloseWindow(window.id))
        .unwrap();
    assert!(router.shell_projection().windows.is_empty());

    cleanup(&path);
}

#[test]
fn select_outline_umodel_root_subject_and_component_render_selection() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
        <component name="Panel"/>
    </package>
    <dependency from="App::Window" to="App::Panel" label="calls"/>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();

    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 1);
    let window = shell.windows[0].clone();
    assert_eq!(window.title, "model.umodel");
    assert_eq!(window.bounds.width, 520.0);
    assert_eq!(window.bounds.height, 420.0);
    let display = router.display_projection();
    assert_eq!(display.outline.len(), 1);
    let package_row = &display.outline[0];
    assert_eq!(display.selection.selected, None);
    assert_eq!(display.selection.outline, None);
    assert_eq!(display.selection.render, Some(package_row.id));

    let component_id = find_row(&display.outline, "Window").unwrap().id;
    router
        .dispatch(Command::SelectNode {
            node: component_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, Some(component_id));
    assert_eq!(selection.outline, Some(component_id));
    assert_eq!(selection.render, Some(component_id));
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 1);
    assert_eq!(shell.windows[0].subject, window.subject);
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids,
            selected,
            layout,
            ..
        } => {
            assert_ne!(window.subject, RenderSubjectId(component_id));
            assert_eq!(selected, Some(component_id));
            assert!(node_ids.contains(&component_id));
            assert!(!layout.rows.is_empty());
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    cleanup(&path);
}

#[test]
fn save_pending_is_atomic_and_keeps_selection_and_render_ids() {
    let path = temp_path("qmodel");
    let original = model_text();
    let mut router = open_qmodel(&path, original);

    let outline = router.display_projection().outline;
    let statechart_id = find_row(&outline, "SM").unwrap().id;
    let attribute_id = find_row(&outline, "mode").unwrap().id;
    router
        .dispatch(Command::SelectNode {
            node: statechart_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let window = router.shell_projection().windows[0].clone();
    let RenderProjection::Statechart { layout, node_ids, .. } =
        router.render_projection(window.id, &HashSet::new())
    else {
        panic!("statechart expected");
    };
    let state_row = layout
        .rows
        .iter()
        .find(|row| row.kind == crate::application::model_layout::QModelRowKind::State)
        .unwrap();
    let state_id = node_ids[state_row.node];
    router
        .dispatch(Command::SelectNode {
            node: state_id,
            origin: SelectionOrigin::Render,
        })
        .unwrap();

    let before_selection = router.display_projection().selection;
    let before_windows = router.shell_projection().windows;
    let before_revision = router.edit_projection().revision;

    // Save with no pending edits and unchanged text keeps revision/selection.
    router
        .dispatch(Command::Save {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(!router.display_projection().dirty);
    assert_eq!(router.edit_projection().revision, before_revision);
    assert_eq!(router.display_projection().selection, before_selection);
    assert_eq!(router.shell_projection().windows, before_windows);

    // Pending field edit applied before write; selection/render ids unchanged.
    router
        .dispatch(Command::Save {
            pending: vec![PendingEdit {
                node: attribute_id,
                target: ModelEditKind::Attribute("type"),
                value: "u16".into(),
            }],
        })
        .unwrap();
    assert!(router.edit_projection().source_text.contains("type=\"u16\""));
    assert_eq!(router.display_projection().selection, before_selection);
    assert_eq!(router.shell_projection().windows, before_windows);
    assert!(read_fixture(&path).contains("type=\"u16\""));

    // Invalid pending edit fails before writing.
    let saved_text = read_fixture(&path);
    let result = router.dispatch(Command::Save {
        pending: vec![PendingEdit {
            node: NodeId(999_999),
            target: ModelEditKind::Attribute("evt"),
            value: "Bad".into(),
        }],
    });
    assert!(result.is_err());
    assert_eq!(
        router.edit_projection().field_error.as_ref().map(|e| e.target),
        Some(ModelEditKind::Attribute("evt"))
    );
    assert_eq!(read_fixture(&path), saved_text);

    // External conflict rejects save without overwriting disk.
    let external = saved_text.replace("u16", "u32");
    write_fixture(&path, &external);
    let result = router.dispatch(Command::Save {
        pending: Vec::new(),
    });
    assert!(result.is_err());
    assert_eq!(router.display_projection().file_status, FileStatus::Changed);
    assert_eq!(read_fixture(&path), external);

    cleanup(&path);
}

#[test]
fn save_as_validates_and_keeps_old_file_and_revision() {
    let old_path = temp_path("qmodel");
    let new_path = old_path.with_file_name("renamed.qmodel");
    let original = model_text();
    let mut router = open_qmodel(&old_path, original);
    let outline = router.display_projection().outline;
    let statechart_id = find_row(&outline, "SM").unwrap().id;
    router
        .dispatch(Command::SelectNode {
            node: statechart_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let before_revision = router.edit_projection().revision;
    let before_selection = router.display_projection().selection;
    let before_windows = router.shell_projection().windows;

    router
        .dispatch(Command::SaveAs {
            path: new_path.clone(),
            pending: Vec::new(),
        })
        .unwrap();
    assert_eq!(router.display_projection().path.as_deref(), Some(new_path.as_path()));
    assert_eq!(router.edit_projection().revision, before_revision);
    assert_eq!(router.display_projection().selection, before_selection);
    assert_eq!(router.shell_projection().windows, before_windows);
    assert_eq!(read_fixture(&old_path), original);
    assert_eq!(read_fixture(&new_path), original);
    assert_eq!(router.display_projection().file_status, FileStatus::Current);

    // Wrong extension is rejected and writes nothing.
    let wrong = old_path.with_file_name("wrong.umodel");
    let result = router.dispatch(Command::SaveAs {
        path: wrong.clone(),
        pending: Vec::new(),
    });
    assert!(result.is_err());
    assert!(!wrong.exists());

    cleanup(&old_path);
}

#[test]
fn poll_external_reloads_clean_and_keeps_identity() {
    let path = temp_path("qmodel");
    let original = model_text();
    let mut router = open_qmodel(&path, original);
    let outline = router.display_projection().outline;
    let attribute_id = find_row(&outline, "mode").unwrap().id;
    router
        .dispatch(Command::SelectNode {
            node: attribute_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let revision = router.edit_projection().revision;

    let external = original.replace("type=\"u8\"", "type=\"u16\"");
    write_fixture(&path, &external);
    router.dispatch(Command::PollExternal).unwrap();

    assert_eq!(router.edit_projection().source_text, external);
    assert_eq!(router.display_projection().file_status, FileStatus::Current);
    assert!(!router.display_projection().dirty);
    assert!(router.edit_projection().revision > revision);
    assert_eq!(router.edit_projection().selected, Some(attribute_id));
    assert_eq!(
        find_row(&router.display_projection().outline, "mode")
            .unwrap()
            .id,
        attribute_id
    );

    // Dirty local edit + external change only updates status, not text.
    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Attribute("type"),
            value: "u64".into(),
        })
        .unwrap();
    let local_text = router.edit_projection().source_text;
    let local_revision = router.edit_projection().revision;
    let external2 = external.replace("u16", "u32");
    write_fixture(&path, &external2);
    router.dispatch(Command::PollExternal).unwrap();
    assert_eq!(router.display_projection().file_status, FileStatus::Changed);
    assert_eq!(router.edit_projection().source_text, local_text);
    assert_eq!(router.edit_projection().revision, local_revision);

    cleanup(&path);
}

#[test]
fn undo_redo_history_keeps_node_selection_and_save_boundary() {
    let path = temp_path("qmodel");
    let original = model_text();
    let mut router = open_qmodel(&path, original);
    let outline = router.display_projection().outline;
    let attribute_id = find_row(&outline, "mode").unwrap().id;
    router
        .dispatch(Command::SelectNode {
            node: attribute_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();

    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Attribute("type"),
            value: "u16".into(),
        })
        .unwrap();
    assert!(router.display_projection().dirty);
    assert!(router.edit_projection().source_text.contains("type=\"u16\""));
    assert_eq!(router.edit_projection().selected, Some(attribute_id));

    router.dispatch(Command::Undo).unwrap();
    assert!(!router.display_projection().dirty);
    assert_eq!(router.edit_projection().source_text, original);
    assert_eq!(router.edit_projection().selected, Some(attribute_id));
    assert!(
        find_row(&router.display_projection().outline, "mode")
            .unwrap()
            .id
            == attribute_id
    );

    router.dispatch(Command::Redo).unwrap();
    assert!(router.display_projection().dirty);
    assert!(router.edit_projection().source_text.contains("type=\"u16\""));

    router
        .dispatch(Command::Save {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(!router.display_projection().dirty);
    assert!(read_fixture(&path).contains("type=\"u16\""));

    // Saving keeps text history; undo after save only changes working text.
    router.dispatch(Command::Undo).unwrap();
    assert!(router.display_projection().dirty);
    assert_eq!(router.edit_projection().source_text, original);
    assert!(read_fixture(&path).contains("type=\"u16\""));

    // A new document clears history.
    let new_path = path.with_file_name("fresh.qmodel");
    router
        .dispatch(Command::NewModel(new_path.clone()))
        .unwrap();
    assert!(!router.shell_projection().can_undo);
    assert!(!router.shell_projection().can_redo);
    cleanup(&path);
}

#[test]
fn structural_actions_keep_owner_id_and_errors_preserve_text() {
    let path = temp_path("qmodel");
    let original = model_text();
    let mut router = open_qmodel(&path, original);
    let demo_id = find_row(&router.display_projection().outline, "Demo")
        .unwrap()
        .id;
    let revision = router.edit_projection().revision;

    router
        .dispatch(Command::ApplyElementAction {
            node: demo_id,
            action: crate::application::model_editing::ElementAction::AddClass,
        })
        .unwrap();
    let edited = router.edit_projection().source_text;
    assert!(edited.contains("class"));
    assert!(router.edit_projection().revision > revision);
    assert_eq!(router.edit_projection().selected, None);
    assert_eq!(
        find_row(&router.display_projection().outline, "Demo")
            .unwrap()
            .id,
        demo_id
    );

    let before = router.edit_projection().source_text;
    let result = router.dispatch(Command::CommitField {
        node: NodeId(999_999),
        target: ModelEditKind::Attribute("type"),
        value: "u32".into(),
    });
    assert!(result.is_err());
    assert_eq!(router.edit_projection().source_text, before);
    assert_eq!(
        router.edit_projection().field_error.as_ref().map(|e| e.target),
        Some(ModelEditKind::Attribute("type"))
    );

    // File reparenting command preserves the model operation and clears selection.
    let files_path = temp_path("qmodel");
    let files = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<file path="docs/"/>
<file path="src.rs"/>
</model>
"#;
    let mut files_router = open_qmodel(&files_path, files);
    let source_id = find_row(&files_router.display_projection().outline, "src.rs")
        .unwrap()
        .id;
    let target_id = find_row(&files_router.display_projection().outline, "docs/")
        .unwrap()
        .id;
    files_router
        .dispatch(Command::SelectNode {
            node: source_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    files_router
        .dispatch(Command::ReparentFile {
            source: source_id,
            target: target_id,
        })
        .unwrap();
    assert!(files_router.edit_projection().source_text.contains("docs/src.rs"));
    assert_eq!(files_router.display_projection().selection.selected, None);
    assert!(
        find_row(&files_router.display_projection().outline, "src.rs")
            .unwrap()
            .id
            == source_id
    );
    cleanup(&path);
    cleanup(&files_path);
}

#[test]
fn pure_backend_modules_have_no_gpui_or_direct_file_io() {
    let pure_modules = [
        ("backend_runtime.rs", include_str!("backend_runtime.rs")),
        ("contracts.rs", include_str!("contracts.rs")),
        ("document_runtime.rs", include_str!("document_runtime.rs")),
        ("model_core.rs", include_str!("model_core.rs")),
        ("model_editing.rs", include_str!("model_editing.rs")),
        ("model_layout.rs", include_str!("model_layout.rs")),
        ("navigation_state.rs", include_str!("navigation_state.rs")),
        ("node_catalog.rs", include_str!("node_catalog.rs")),
        ("projection_service.rs", include_str!("projection_service.rs")),
        ("window_runtime.rs", include_str!("window_runtime.rs")),
        (
            "private_hsms/mod.rs",
            include_str!("private_hsms/mod.rs"),
        ),
        (
            "private_hsms/document_lifecycle.rs",
            include_str!("private_hsms/document_lifecycle.rs"),
        ),
        (
            "private_hsms/input_context.rs",
            include_str!("private_hsms/input_context.rs"),
        ),
        (
            "private_hsms/save_transaction.rs",
            include_str!("private_hsms/save_transaction.rs"),
        ),
        (
            "private_hsms/window_session.rs",
            include_str!("private_hsms/window_session.rs"),
        ),
    ];
    for (name, source) in pure_modules {
        assert!(!source.contains("gpui"), "{name} referenced GPUI");
        assert!(!source.contains("std::fs"), "{name} performed direct file I/O");
        assert!(!source.contains("fs::"), "{name} performed direct file I/O");
    }
    let store_source = include_str!("model_file_store.rs");
    assert!(store_source.contains("std::fs::write"), "ModelFileStore owns writes");
    let monitor_source = include_str!("file_monitor.rs");
    assert!(monitor_source.contains("std::fs::read"), "ModelFileStore owns baseline reads");
    for (name, source) in [
        ("file_monitor.rs", monitor_source),
        ("model_file_store.rs", store_source),
    ] {
        assert!(!source.contains("gpui"), "{name} referenced GPUI");
    }
    let app_state = include_str!("../ui/app_state.rs");
    assert!(app_state.contains("use gpui_kit::*;"), "AppState is the GPUI bridge");
    assert!(app_state.contains("CommandRouter"), "AppState delegates only to CommandRouter");
    assert!(!app_state.contains("std::fs"), "AppState performs no direct I/O");
}
