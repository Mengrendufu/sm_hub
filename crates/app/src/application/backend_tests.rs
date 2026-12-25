use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::application::backend_runtime::CommandRouter;
use crate::application::contracts::{
    CodegenLanguage, Command, NodeId, OutlineKind, OutlineRow, PendingEdit, RenderMode,
    RenderProjection, RenderSubjectId, SelectionOrigin, WindowKind,
};
use crate::application::file_monitor::FileStatus;
use crate::application::model_editing::{InspectorEditControl, ModelEditKind};
use crate::application::model_layout::{RelKind, UModelRowKind};
use crate::application::model_file_store::ModelFileStore;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

fn temp_path(ext: &str) -> PathBuf {
    let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("sm_hub_backend_{}_{id}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!("model.{ext}"))
}

fn clear_readonly_tree(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                clear_readonly_tree(&entry.path());
            }
        }
    }
    let mut perms = meta.permissions();
    if perms.readonly() {
        perms.set_readonly(false);
        let _ = fs::set_permissions(path, perms);
    }
}

fn cleanup(path: &Path) {
    if let Some(parent) = path.parent() {
        clear_readonly_tree(parent);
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

    // Statechart outline selection opens the render window while the
    // outline/editor selection remains on the statechart. The new render view
    // starts unfocused (Esc-equivalent), so it does not preselect the
    // statechart row.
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
    assert_eq!(selection.render, None);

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
    assert_eq!(selected, None);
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

fn multi_statechart_text() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle"/>
</statechart>
</class>
<class name="Alarm">
<statechart evt="AlarmEvt">
<initial target="armed"/>
<state name="armed"/>
</statechart>
</class>
</package>
</model>
"#
}

fn statechart_id_for_class(rows: &[OutlineRow], class_label: &str) -> NodeId {
    let class_row = find_row(rows, class_label).expect("class row");
    class_row
        .children
        .iter()
        .find(|row| row.kind == OutlineKind::Statechart)
        .expect("statechart row")
        .id
}

fn file_template_text() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<file path="src/main.rs"><text><![CDATA[fn main() {}]]></text></file>
<file path="src/lib.rs"/>
<file path="docs/"/>
</model>
"#
}

#[test]
fn qmodel_file_templates_open_edit_and_reuse_windows() {
    let path = temp_path("qmodel");
    let mut router = open_qmodel(&path, file_template_text());
    let outline = router.display_projection().outline;
    let main_row = find_row(&outline, "main.rs").expect("main file row");
    assert_eq!(main_row.kind, OutlineKind::File);
    let main_id = main_row.id;
    let lib_id = find_row(&outline, "lib.rs").expect("lib file row").id;
    let dir_row = find_row(&outline, "docs/").expect("directory row");
    assert_eq!(dir_row.kind, OutlineKind::Directory);
    let dir_id = dir_row.id;
    assert!(router.shell_projection().windows.is_empty());

    router
        .dispatch(Command::SelectNode {
            node: main_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 1);
    let main_window = shell.windows[0].clone();
    assert_eq!(main_window.kind, WindowKind::File);
    assert_eq!(main_window.subject, RenderSubjectId(main_id));
    assert_eq!(main_window.title, "file — src/main.rs");
    assert_eq!(main_window.mode, RenderMode::Diagram);
    assert_eq!(main_window.bounds.width, 440.0);
    assert_eq!(main_window.bounds.height, 230.0);
    assert_eq!(shell.focused_window, Some(main_window.id));
    let selection = router.display_projection().selection;
    assert_eq!(selection.selected, Some(main_id));
    assert_eq!(selection.outline, Some(main_id));
    assert_eq!(selection.render, Some(main_id));
    match router.render_projection(main_window.id, &HashSet::new()) {
        RenderProjection::File { node, path, text } => {
            assert_eq!(node, main_id);
            assert_eq!(path, "src/main.rs");
            assert_eq!(text, "fn main() {}");
        }
        other => panic!("expected file projection, got {other:?}"),
    }

    let edited_text = "fn main() {\n    let x = 1;\n}";
    router
        .dispatch(Command::CommitField {
            node: main_id,
            target: ModelEditKind::FileText,
            value: edited_text.into(),
        })
        .unwrap();
    assert!(router.display_projection().dirty);
    assert_eq!(router.display_projection().selection, selection);
    assert_eq!(router.shell_projection().windows, shell.windows);
    match router.render_projection(main_window.id, &HashSet::new()) {
        RenderProjection::File { node, path, text } => {
            assert_eq!(node, main_id);
            assert_eq!(path, "src/main.rs");
            assert_eq!(text, edited_text);
        }
        other => panic!("expected updated file projection, got {other:?}"),
    }

    // File windows have no RenderMode switch.
    router
        .dispatch(Command::ToggleWindowMode(main_window.id))
        .unwrap();
    let after_toggle = router.shell_projection();
    assert_eq!(after_toggle.windows, shell.windows);
    assert_eq!(
        after_toggle
            .windows
            .iter()
            .find(|window| window.id == main_window.id)
            .unwrap()
            .mode,
        RenderMode::Diagram
    );
    assert_eq!(after_toggle.focused_window, Some(main_window.id));

    // Another file opens its own cascaded window.
    router
        .dispatch(Command::SelectNode {
            node: lib_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell_two = router.shell_projection();
    assert_eq!(shell_two.windows.len(), 2);
    let lib_window = shell_two
        .windows
        .iter()
        .find(|window| window.subject == RenderSubjectId(lib_id))
        .expect("lib window")
        .clone();
    assert_eq!(lib_window.kind, WindowKind::File);
    assert_eq!(lib_window.title, "file — src/lib.rs");
    assert_ne!(lib_window.id, main_window.id);
    assert_eq!(lib_window.bounds.x, 48.0 + 26.0);
    assert_eq!(lib_window.bounds.y, 48.0 + 22.0);
    assert_eq!(shell_two.focused_window, Some(lib_window.id));
    match router.render_projection(lib_window.id, &HashSet::new()) {
        RenderProjection::File { node, path, text } => {
            assert_eq!(node, lib_id);
            assert_eq!(path, "src/lib.rs");
            assert_eq!(text, "");
        }
        other => panic!("expected empty file projection, got {other:?}"),
    }

    // Reselecting the first file reuses and raises its window.
    router
        .dispatch(Command::SelectNode {
            node: main_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell_three = router.shell_projection();
    assert_eq!(shell_three.windows.len(), 2);
    assert_eq!(shell_three.focused_window, Some(main_window.id));
    assert_eq!(
        shell_three.windows.last().map(|window| window.id),
        Some(main_window.id)
    );

    // Selecting a directory keeps the existing windows and render selection.
    let before_dir_windows = shell_three.windows.clone();
    router
        .dispatch(Command::SelectNode {
            node: dir_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let dir_selection = router.display_projection().selection;
    assert_eq!(dir_selection.selected, Some(dir_id));
    assert_eq!(dir_selection.outline, Some(dir_id));
    assert_eq!(dir_selection.render, Some(main_id));
    assert_eq!(router.shell_projection().windows, before_dir_windows);

    cleanup(&path);
}

#[test]
fn select_qmodel_statecharts_opens_one_window_per_subject() {
    let path = temp_path("qmodel");
    let mut router = open_qmodel(&path, multi_statechart_text());
    let outline = router.display_projection().outline;
    let flow_id = statechart_id_for_class(&outline, "Flow");
    let alarm_id = statechart_id_for_class(&outline, "Alarm");

    router
        .dispatch(Command::SelectNode {
            node: flow_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 1);
    let flow_window = shell.windows[0].clone();
    assert_eq!(flow_window.subject, RenderSubjectId(flow_id));
    assert_eq!(flow_window.title, "Flow");
    assert_eq!(flow_window.bounds.x, 48.0);
    assert_eq!(shell.focused_window, Some(flow_window.id));

    router
        .dispatch(Command::ToggleWindowMode(flow_window.id))
        .unwrap();
    assert_eq!(
        router.shell_projection().windows[0].mode,
        RenderMode::Source
    );

    // Selecting another statechart opens a cascaded window and focuses it.
    router
        .dispatch(Command::SelectNode {
            node: alarm_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 2);
    let alarm_window = shell
        .windows
        .iter()
        .find(|window| window.subject == RenderSubjectId(alarm_id))
        .expect("alarm window")
        .clone();
    assert_eq!(alarm_window.title, "Alarm");
    assert_ne!(alarm_window.id, flow_window.id);
    assert_eq!(alarm_window.bounds.x, 48.0 + 26.0);
    assert_eq!(alarm_window.bounds.y, 48.0 + 22.0);
    assert_eq!(shell.focused_window, Some(alarm_window.id));
    assert_eq!(
        shell
            .windows
            .iter()
            .find(|window| window.id == flow_window.id)
            .expect("flow window")
            .mode,
        RenderMode::Source
    );

    // Reselecting the first statechart reuses its window, keeps its mode,
    // and brings it to the front.
    router
        .dispatch(Command::SelectNode {
            node: flow_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let shell = router.shell_projection();
    assert_eq!(shell.windows.len(), 2);
    let flow_again = shell
        .windows
        .iter()
        .find(|window| window.id == flow_window.id)
        .expect("flow window");
    assert_eq!(flow_again.subject, RenderSubjectId(flow_id));
    assert_eq!(flow_again.mode, RenderMode::Source);
    assert_eq!(shell.focused_window, Some(flow_window.id));
    assert_eq!(shell.windows.last().map(|window| window.id), Some(flow_window.id));

    cleanup(&path);
}

#[test]
fn umodel_nested_relation_owner_and_realize_link_projection() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Provider">
            <realize to="App::Consumer::IContract" label="implements"/>
        </component>
        <component name="Consumer">
            <interface name="IContract" role="requires"/>
        </component>
    </package>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();
    let window = router.shell_projection().windows[0].clone();
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout { layout, .. } => {
            let provider_row = layout
                .rows
                .iter()
                .position(|row| row.label == "Provider")
                .expect("provider row");
            let target_row = layout
                .rows
                .iter()
                .position(|row| row.label == "IContract")
                .expect("interface row");
            let realize_row = layout
                .rows
                .iter()
                .position(|row| row.kind == UModelRowKind::Realize)
                .expect("realize row");
            assert_eq!(
                layout.rows[realize_row].parent_row,
                Some(provider_row),
                "realize row must be owned by its enclosing Provider component"
            );
            assert_eq!(layout.rows[realize_row].target, "App::Consumer::IContract");
            let link = layout
                .links
                .iter()
                .find(|link| link.kind == RelKind::Realize)
                .expect("realize relation line");
            assert_eq!(link.source_row, realize_row);
            assert_eq!(link.target_row, target_row);
            assert_eq!(link.label, "implements");
        }
        other => panic!("unexpected projection: {other:?}"),
    }
    cleanup(&path);
}

#[test]
fn select_outline_umodel_root_subject_and_component_render_selection() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window">
            <dependency to="App::Panel" label="calls"/>
        </component>
        <component name="Panel"/>
    </package>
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
    assert_eq!(display.selection.selected, None);
    assert_eq!(display.selection.outline, None);
    assert_eq!(display.selection.render, None);
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout { selected, .. } => assert_eq!(selected, None),
        other => panic!("unexpected projection: {other:?}"),
    }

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
fn umodel_kind_conversion_keeps_selection_and_restores_on_undo() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window">
            <component name="Inner"/>
        </component>
        <component name="Panel">
            <dependency to="App::Window" label="calls"/>
        </component>
    </package>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();

    let outline = router.display_projection().outline;
    let window_id = find_row(&outline, "Window").unwrap().id;
    let inner_id = find_row(&outline, "Inner").unwrap().id;
    router
        .dispatch(Command::SelectNode {
            node: window_id,
            origin: SelectionOrigin::Outline,
        })
        .unwrap();
    let window = router.shell_projection().windows[0].clone();
    let selected = router.display_projection().selection;
    assert_eq!(selected.selected, Some(window_id));
    assert_eq!(selected.outline, Some(window_id));
    assert_eq!(selected.render, Some(window_id));

    router
        .dispatch(Command::CommitField {
            node: window_id,
            target: ModelEditKind::ElementKind,
            value: "subsystem".into(),
        })
        .unwrap();

    let edit = router.edit_projection();
    assert_eq!(edit.selected, Some(window_id));
    assert!(edit.source_text.contains("<subsystem name=\"Window\">"));
    let info = edit.info.expect("inspector info");
    assert_eq!(info.title, "subsystem Window");
    assert!(info
        .fields
        .iter()
        .any(|(label, value)| label == "Kind" && value == "subsystem"));
    let kind = info
        .edits
        .iter()
        .find(|edit| edit.target == ModelEditKind::ElementKind)
        .expect("Kind edit");
    assert_eq!(kind.value, "subsystem");
    assert_eq!(
        kind.control,
        InspectorEditControl::Select(vec!["subsystem".into(), "component".into()])
    );

    let display = router.display_projection();
    assert_eq!(display.selection.selected, Some(window_id));
    assert_eq!(display.selection.outline, Some(window_id));
    assert_eq!(display.selection.render, Some(window_id));
    let window_row = find_row(&display.outline, "Window").unwrap();
    assert_eq!(window_row.id, window_id);
    assert_eq!(window_row.kind, OutlineKind::Subsystem);
    assert_eq!(find_row(&display.outline, "Inner").unwrap().id, inner_id);
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            selected,
            node_ids,
            ..
        } => {
            assert_eq!(selected, Some(window_id));
            assert!(node_ids.contains(&window_id));
            assert!(node_ids.contains(&inner_id));
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    router.dispatch(Command::Undo).unwrap();

    let edit = router.edit_projection();
    assert_eq!(edit.selected, Some(window_id));
    assert!(edit.source_text.contains("<component name=\"Window\">"));
    let info = edit.info.expect("inspector info after undo");
    assert_eq!(info.title, "component Window");
    assert!(info
        .fields
        .iter()
        .any(|(label, value)| label == "Kind" && value == "component"));
    let kind = info
        .edits
        .iter()
        .find(|edit| edit.target == ModelEditKind::ElementKind)
        .expect("Kind edit after undo");
    assert_eq!(kind.value, "component");
    assert_eq!(
        kind.control,
        InspectorEditControl::Select(vec!["subsystem".into(), "component".into()])
    );

    let display = router.display_projection();
    assert_eq!(display.selection.selected, Some(window_id));
    assert_eq!(display.selection.outline, Some(window_id));
    assert_eq!(display.selection.render, Some(window_id));
    let window_row = find_row(&display.outline, "Window").unwrap();
    assert_eq!(window_row.id, window_id);
    assert_eq!(window_row.kind, OutlineKind::Component);
    assert_eq!(find_row(&display.outline, "Inner").unwrap().id, inner_id);
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            selected,
            node_ids,
            ..
        } => {
            assert_eq!(selected, Some(window_id));
            assert!(node_ids.contains(&window_id));
            assert!(node_ids.contains(&inner_id));
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    cleanup(&path);
}

#[test]
fn umodel_relation_kind_conversion_keeps_selected_relation_and_updates_layout() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window">
            <dependency to="App::IContract" label="calls"/>
        </component>
        <interface name="IContract" role="provides"/>
    </package>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();
    let window_id = router.shell_projection().windows[0].id;
    let relation_id = match router.render_projection(window_id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids, layout, ..
        } => {
            let row = layout
                .rows
                .iter()
                .find(|row| row.kind == UModelRowKind::Dependency)
                .expect("dependency row");
            node_ids[row.node]
        }
        other => panic!("unexpected projection: {other:?}"),
    };

    router
        .dispatch(Command::SelectNode {
            node: relation_id,
            origin: SelectionOrigin::Render,
        })
        .unwrap();
    let edit = router.edit_projection();
    assert_eq!(edit.selected, Some(relation_id));
    let info = edit.info.expect("inspector info");
    assert_eq!(info.title, "dependency");
    let kind = info
        .edits
        .iter()
        .find(|edit| edit.target == ModelEditKind::RelationKind)
        .expect("relation kind edit");
    assert_eq!(kind.value, "dependency");
    assert_eq!(
        kind.control,
        InspectorEditControl::Select(vec!["dependency".into(), "realize".into()])
    );

    router
        .dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::RelationKind,
            value: "realize".into(),
        })
        .unwrap();

    let edit = router.edit_projection();
    assert_eq!(edit.selected, Some(relation_id));
    assert!(edit
        .source_text
        .contains("<realize to=\"App::IContract\" label=\"calls\"/>"));
    let info = edit.info.expect("inspector info after conversion");
    assert_eq!(info.title, "realize");
    assert!(info
        .fields
        .iter()
        .any(|(label, value)| label == "Kind" && value == "realize"));
    match router.render_projection(window_id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            selected,
            node_ids,
            layout,
            ..
        } => {
            assert_eq!(selected, Some(relation_id));
            assert!(node_ids.contains(&relation_id));
            assert!(layout
                .rows
                .iter()
                .any(|row| row.kind == UModelRowKind::Realize));
            assert!(!layout
                .rows
                .iter()
                .any(|row| row.kind == UModelRowKind::Dependency));
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    router.dispatch(Command::Undo).unwrap();
    let edit = router.edit_projection();
    assert_eq!(edit.selected, Some(relation_id));
    assert!(edit
        .source_text
        .contains("<dependency to=\"App::IContract\" label=\"calls\"/>"));
    match router.render_projection(window_id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            selected,
            node_ids,
            layout,
            ..
        } => {
            assert_eq!(selected, Some(relation_id));
            assert!(node_ids.contains(&relation_id));
            assert!(layout
                .rows
                .iter()
                .any(|row| row.kind == UModelRowKind::Dependency));
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    cleanup(&path);
}

#[test]
fn umodel_relation_kind_conversion_rejects_interface_owner_and_non_interface_target() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Provider">
            <dependency to="App::Consumer" label="component target"/>
        </component>
        <interface name="IUser" role="provides">
            <dependency to="App::IContract" label="interface owner"/>
        </interface>
        <interface name="IContract" role="provides"/>
        <component name="Consumer"/>
    </package>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();
    let window_id = router.shell_projection().windows[0].id;
    let mut relations = Vec::new();
    match router.render_projection(window_id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids, layout, ..
        } => {
            for row in layout
                .rows
                .iter()
                .filter(|row| row.kind == UModelRowKind::Dependency)
            {
                relations.push((node_ids[row.node], row.meta.clone()));
            }
        }
        other => panic!("unexpected projection: {other:?}"),
    }
    assert_eq!(relations.len(), 2);
    let before = router.edit_projection().source_text;
    for (relation_id, meta) in relations {
        assert!(
            meta.contains("component target") || meta.contains("interface owner"),
            "{meta}"
        );
        router
            .dispatch(Command::SelectNode {
                node: relation_id,
                origin: SelectionOrigin::Render,
            })
            .unwrap();
        let kind = router
            .edit_projection()
            .info
            .expect("inspector info")
            .edits
            .into_iter()
            .find(|edit| edit.target == ModelEditKind::RelationKind)
            .expect("relation kind edit");
        assert_eq!(
            kind.control,
            InspectorEditControl::Select(vec!["dependency".into()])
        );
        let result = router.dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::RelationKind,
            value: "realize".into(),
        });
        assert!(result.is_err(), "{meta}");
        let edit = router.edit_projection();
        assert_eq!(edit.source_text, before);
        assert_eq!(
            edit.field_error.as_ref().map(|error| error.target),
            Some(ModelEditKind::RelationKind)
        );
    }
    cleanup(&path);
}

#[test]
fn umodel_realize_owner_actions_target_options_and_invalid_target_rejection() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
        <component name="Panel"/>
        <subsystem name="Core"/>
        <interface name="IContract" role="provides"/>
    </package>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();
    let outline = router.display_projection().outline;
    let window_id = find_row(&outline, "Window").unwrap().id;
    let package_id = find_row(&outline, "App").unwrap().id;
    let interface_id = find_row(&outline, "IContract").unwrap().id;
    let window = router.shell_projection().windows[0].clone();

    router
        .dispatch(Command::ApplyElementAction {
            node: window_id,
            action: crate::application::model_editing::ElementAction::AddRealize,
        })
        .unwrap();
    let edit = router.edit_projection();
    assert!(edit.source_text.contains("<realize/>"));
    assert!(!edit.source_text.contains("to="));
    assert!(router.display_projection().diagnostics.is_empty());

    let before_invalid_actions = router.edit_projection().source_text;
    for owner_id in [package_id, interface_id] {
        let result = router.dispatch(Command::ApplyElementAction {
            node: owner_id,
            action: crate::application::model_editing::ElementAction::AddRealize,
        });
        assert!(result.is_err());
        assert_eq!(
            router.edit_projection().source_text,
            before_invalid_actions
        );
    }

    let relation_id = match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids, layout, ..
        } => {
            let row = layout
                .rows
                .iter()
                .find(|row| row.kind == UModelRowKind::Realize)
                .expect("unbound realize row");
            assert!(row.target.is_empty());
            assert!(row.meta.contains("no target"), "{}", row.meta);
            assert!(!layout.links.iter().any(|link| link.kind == RelKind::Realize));
            node_ids[row.node]
        }
        other => panic!("unexpected projection: {other:?}"),
    };

    router
        .dispatch(Command::SelectNode {
            node: relation_id,
            origin: SelectionOrigin::Render,
        })
        .unwrap();
    let info = router.edit_projection().info.expect("inspector info");
    let target = info
        .edits
        .into_iter()
        .find(|edit| edit.target == ModelEditKind::Attribute("to"))
        .expect("Target edit");
    assert_eq!(target.value, "(none)");
    assert_eq!(
        target.control,
        InspectorEditControl::Select(vec![
            "(none)".into(),
            "App::IContract".into(),
        ])
    );

    let before_invalid_target = router.edit_projection().source_text;
    for invalid in ["App::Panel", "App::Core", "App::Window", "App::Missing"] {
        let result = router.dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::Attribute("to"),
            value: invalid.into(),
        });
        assert!(result.is_err(), "invalid realize target {invalid}");
        let edit = router.edit_projection();
        assert_eq!(edit.source_text, before_invalid_target);
        assert_eq!(
            edit.field_error.as_ref().map(|error| error.target),
            Some(ModelEditKind::Attribute("to"))
        );
    }
    router
        .dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::Attribute("to"),
            value: "App::IContract".into(),
        })
        .unwrap();
    assert!(router
        .edit_projection()
        .source_text
        .contains("<realize to=\"App::IContract\"/>"));
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids, layout, ..
        } => {
            let relation_row = layout
                .rows
                .iter()
                .position(|row| row.kind == UModelRowKind::Realize)
                .expect("realize row");
            let interface_row = layout
                .rows
                .iter()
                .position(|row| row.label == "IContract")
                .expect("interface row");
            assert_eq!(node_ids[layout.rows[relation_row].node], relation_id);
            assert_eq!(layout.rows[relation_row].target, "App::IContract");
            let link = layout
                .links
                .iter()
                .find(|link| link.kind == RelKind::Realize)
                .expect("realize link");
            assert_eq!(link.source_row, relation_row);
            assert_eq!(link.target_row, interface_row);
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    let before_retarget = router.edit_projection().source_text;
    for invalid in ["App::Panel", "App::Core"] {
        let result = router.dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::Attribute("to"),
            value: invalid.into(),
        });
        assert!(result.is_err(), "realize retarget {invalid}");
        assert_eq!(router.edit_projection().source_text, before_retarget);
    }

    router
        .dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::Attribute("to"),
            value: "(none)".into(),
        })
        .unwrap();
    let edit = router.edit_projection();
    assert!(edit.source_text.contains("<realize/>"));
    assert!(!edit.source_text.contains("to="));

    cleanup(&path);
}

#[test]
fn umodel_unbound_relation_layout_inspector_target_and_clear() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>

<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
        <component name="Panel"/>
        <interface name="IContract" role="provides"/>
    </package>
</umodel>
"#;
    write_fixture(&path, text);
    let mut router = CommandRouter::new();
    router
        .dispatch(Command::OpenModel(path.to_path_buf()))
        .unwrap();
    let window_id = find_row(&router.display_projection().outline, "Window")
        .unwrap()
        .id;
    router
        .dispatch(Command::ApplyElementAction {
            node: window_id,
            action: crate::application::model_editing::ElementAction::AddDependency,
        })
        .unwrap();
    let edit = router.edit_projection();
    assert!(edit.source_text.contains("<dependency/>"));
    assert!(!edit.source_text.contains("to="));
    assert!(router.display_projection().diagnostics.is_empty());

    let window = router.shell_projection().windows[0].clone();
    let relation_id = match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids,
            layout,
            ..
        } => {
            let row = layout
                .rows
                .iter()
                .find(|row| row.kind == UModelRowKind::Dependency)
                .expect("unbound dependency row");
            assert!(row.target.is_empty());
            assert!(row.meta.contains("no target"), "{}", row.meta);
            assert!(!layout.links.iter().any(|link| link.kind == RelKind::Dependency));
            node_ids[row.node]
        }
        other => panic!("unexpected projection: {other:?}"),
    };

    router
        .dispatch(Command::SelectNode {
            node: relation_id,
            origin: SelectionOrigin::Render,
        })
        .unwrap();
    let edit = router.edit_projection();
    assert_eq!(edit.selected, Some(relation_id));
    let info = edit.info.expect("inspector info");
    assert_eq!(info.title, "dependency");
    assert!(!info.fields.iter().any(|(label, _)| label == "To"));
    let target = info
        .edits
        .iter()
        .find(|edit| edit.target == ModelEditKind::Attribute("to"))
        .expect("Target edit");
    assert_eq!(target.label, "Target");
    assert_eq!(target.value, "(none)");
    assert_eq!(
        target.control,
        InspectorEditControl::Select(vec![
            "(none)".into(),
            "App::Panel".into(),
            "App::IContract".into(),
        ])
    );

    router
        .dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::Attribute("to"),
            value: "App::Panel".into(),
        })
        .unwrap();
    assert!(router
        .edit_projection()
        .source_text
        .contains("<dependency to=\"App::Panel\"/>"));
    let edit = router.edit_projection();
    let target = edit
        .info
        .expect("inspector info after target edit")
        .edits
        .into_iter()
        .find(|edit| edit.target == ModelEditKind::Attribute("to"))
        .expect("Target edit after commit");
    assert_eq!(target.value, "App::Panel");
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids, layout, ..
        } => {
            let relation_row = layout
                .rows
                .iter()
                .position(|row| row.kind == UModelRowKind::Dependency)
                .expect("dependency row");
            let panel_row = layout
                .rows
                .iter()
                .position(|row| row.label == "Panel")
                .expect("panel row");
            assert_eq!(node_ids[layout.rows[relation_row].node], relation_id);
            assert_eq!(layout.rows[relation_row].target, "App::Panel");
            let link = layout
                .links
                .iter()
                .find(|link| link.kind == RelKind::Dependency)
                .expect("dependency link");
            assert_eq!(link.source_row, relation_row);
            assert_eq!(link.target_row, panel_row);
        }
        other => panic!("unexpected projection: {other:?}"),
    }

    let before_invalid = router.edit_projection().source_text;
    let result = router.dispatch(Command::CommitField {
        node: relation_id,
        target: ModelEditKind::Attribute("to"),
        value: "App::Window".into(),
    });
    assert!(result.is_err());
    assert_eq!(router.edit_projection().source_text, before_invalid);
    assert_eq!(
        router.edit_projection().field_error.as_ref().map(|e| e.target),
        Some(ModelEditKind::Attribute("to"))
    );

    router
        .dispatch(Command::CommitField {
            node: relation_id,
            target: ModelEditKind::Attribute("to"),
            value: "(none)".into(),
        })
        .unwrap();
    let edit = router.edit_projection();
    assert!(edit.source_text.contains("<dependency/>"));
    assert!(!edit.source_text.contains("to="));
    match router.render_projection(window.id, &HashSet::new()) {
        RenderProjection::UModelLayout {
            node_ids, layout, ..
        } => {
            let relation_row = layout
                .rows
                .iter()
                .find(|row| row.kind == UModelRowKind::Dependency)
                .expect("cleared dependency row");
            assert!(relation_row.target.is_empty());
            assert!(relation_row.meta.contains("no target"));
            assert_eq!(node_ids[relation_row.node], relation_id);
            assert!(!layout.links.iter().any(|link| link.kind == RelKind::Dependency));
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

    // External conflict rejects save without overwriting disk, then loads the
    // authoritative external content and discards local edits (including
    // pending edits applied before the baseline check).
    let external = saved_text.replace("u16", "u32");
    write_fixture(&path, &external);
    let result = router.dispatch(Command::Save {
        pending: vec![PendingEdit {
            node: attribute_id,
            target: ModelEditKind::Attribute("type"),
            value: "u64".into(),
        }],
    });
    let message = result.unwrap_err();
    assert!(
        message.contains("external content loaded") && message.contains("local edits discarded"),
        "{message}"
    );
    assert_eq!(router.display_projection().file_status, FileStatus::Current);
    assert_eq!(router.edit_projection().source_text, external);
    assert!(!router.display_projection().dirty);
    assert_eq!(router.display_projection().selection, before_selection);
    assert_eq!(router.edit_projection().selected, Some(state_id));
    assert_eq!(
        router.display_projection().error.as_deref(),
        Some(message.as_str())
    );
    assert!(router.edit_projection().field_error.is_none());
    assert!(!router.shell_projection().can_undo);
    assert!(!router.shell_projection().can_redo);
    assert_eq!(read_fixture(&path), external);
    assert!(
        find_row(&router.display_projection().outline, "mode")
            .unwrap()
            .id
            == attribute_id
    );

    cleanup(&path);
}

#[test]
fn clear_selection_revision_is_observable_when_selection_is_already_empty() {
    let mut router = CommandRouter::new();
    let before = router.version();
    router.dispatch(Command::ClearSelection).unwrap();
    assert_eq!(router.version(), before.wrapping_add(1));
    let after_first = router.version();
    router.dispatch(Command::ClearSelection).unwrap();
    assert_eq!(router.version(), after_first.wrapping_add(1));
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

    // Dirty local edit + external change: external content wins, local edit
    // and history are discarded while selection/NodeId stays stable.
    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Attribute("type"),
            value: "u32".into(),
        })
        .unwrap();
    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Attribute("type"),
            value: "u64".into(),
        })
        .unwrap();
    router.dispatch(Command::Undo).unwrap();
    let local_revision = router.edit_projection().revision;
    assert!(router.display_projection().dirty);
    assert!(router.shell_projection().can_undo);
    assert!(router.shell_projection().can_redo);
    let external2 = external.replace("u16", "u128");
    write_fixture(&path, &external2);
    router.dispatch(Command::PollExternal).unwrap();
    assert_eq!(router.edit_projection().source_text, external2);
    assert!(!router.display_projection().dirty);
    assert_eq!(router.display_projection().file_status, FileStatus::Current);
    assert!(router.edit_projection().revision > local_revision);
    assert_eq!(router.edit_projection().selected, Some(attribute_id));
    assert_eq!(
        find_row(&router.display_projection().outline, "mode")
            .unwrap()
            .id,
        attribute_id
    );
    assert!(!router.shell_projection().can_undo);
    assert!(!router.shell_projection().can_redo);
    assert!(router.edit_projection().field_error.is_none());
    assert_eq!(read_fixture(&path), external2);

    cleanup(&path);
}

#[test]
fn poll_external_loads_parse_invalid_text_authoritatively() {
    let path = temp_path("qmodel");
    let original = model_text();
    let mut router = open_qmodel(&path, original);

    let broken =
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model format=\"qmodel-1\"><unclosed>";
    write_fixture(&path, broken);
    router.dispatch(Command::PollExternal).unwrap();

    assert_eq!(router.edit_projection().source_text, broken);
    assert_eq!(router.display_projection().file_status, FileStatus::Current);
    assert!(!router.display_projection().dirty);
    assert!(!router.display_projection().diagnostics.is_empty());
    assert!(router.display_projection().error.is_some());
    assert_eq!(read_fixture(&path), broken);

    cleanup(&path);
}

#[test]
fn poll_external_unreadable_preserves_local_text_and_allows_recovery() {
    let path = temp_path("qmodel");
    let original = model_text();
    let mut router = open_qmodel(&path, original);
    let attribute_id = find_row(&router.display_projection().outline, "mode")
        .unwrap()
        .id;
    router
        .dispatch(Command::CommitField {
            node: attribute_id,
            target: ModelEditKind::Attribute("type"),
            value: "u16".into(),
        })
        .unwrap();
    let local_text = router.edit_projection().source_text;

    fs::write(&path, [0xff_u8, 0xfe, 0xfd]).unwrap();
    router.dispatch(Command::PollExternal).unwrap();
    assert_eq!(router.display_projection().file_status, FileStatus::Unreadable);
    assert_eq!(router.edit_projection().source_text, local_text);
    assert!(router.display_projection().dirty);

    let external = original.replace("type=\"u8\"", "type=\"u32\"");
    write_fixture(&path, &external);
    router.dispatch(Command::PollExternal).unwrap();
    assert_eq!(router.edit_projection().source_text, external);
    assert_eq!(router.display_projection().file_status, FileStatus::Current);
    assert!(!router.display_projection().dirty);
    assert!(!router.shell_projection().can_undo);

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

fn codegen_text() -> &'static str {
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
<file path="gen/flow.txt"><text><![CDATA[$define_sm${Demo::Flow}]]></text></file>
</model>
"#
}

#[test]
fn codegen_generates_rust_files_readonly_and_reports_status() {
    let path = temp_path("qmodel");
    let mut router = open_qmodel(&path, codegen_text());

    let shell = router.shell_projection();
    assert!(shell.can_generate);
    assert_eq!(shell.codegen_language, Some(CodegenLanguage::Rust));
    assert!(router.display_projection().codegen_status.is_none());

    let output = path.parent().unwrap().join("gen/flow.txt");
    let version = router.version();
    router
        .dispatch(Command::GenerateCode {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(router.version() > version);
    assert!(!router.display_projection().dirty);
    let status = router
        .display_projection()
        .codegen_status
        .expect("codegen status");
    assert!(!status.is_error, "{status:?}");
    assert!(
        status.message.contains("Generated 1 file(s)"),
        "{}",
        status.message
    );
    assert!(output.exists());
    let content = fs::read_to_string(&output).unwrap();
    assert!(content.contains("impl HsmTrait for Flow"), "{content}");
    assert!(fs::metadata(&output).unwrap().permissions().readonly());

    // Second run clears read-only, rewrites, and restores read-only.
    router
        .dispatch(Command::GenerateCode {
            pending: Vec::new(),
        })
        .unwrap();
    let status = router
        .display_projection()
        .codegen_status
        .expect("codegen status");
    assert!(!status.is_error, "{status:?}");
    assert!(fs::metadata(&output).unwrap().permissions().readonly());

    cleanup(&path);
}

#[test]
fn rust_generation_stamps_missing_codegen_attribute_until_save() {
    let path = temp_path("qmodel");
    let unstamped = codegen_text().replace(" codegen=\"Rust\"", "");
    let mut router = open_qmodel(&path, &unstamped);

    assert_eq!(
        router.shell_projection().codegen_language,
        Some(CodegenLanguage::Rust)
    );
    assert!(!router.edit_projection().source_text.contains("codegen="));

    router
        .dispatch(Command::GenerateCode {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(router.display_projection().dirty);
    assert!(router
        .edit_projection()
        .source_text
        .contains("codegen=\"Rust\""));
    assert!(!read_fixture(&path).contains("codegen="));

    router
        .dispatch(Command::Save {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(read_fixture(&path).contains("codegen=\"Rust\""));
    assert!(!router.display_projection().dirty);
    assert!(path.parent().unwrap().join("gen/flow.txt").exists());

    cleanup(&path);
}

#[test]
fn save_stamps_missing_codegen_attribute_with_default_rust() {
    let path = temp_path("qmodel");
    let unstamped = codegen_text().replace(" codegen=\"Rust\"", "");
    let mut router = open_qmodel(&path, &unstamped);

    router
        .dispatch(Command::Save {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(read_fixture(&path).contains("codegen=\"Rust\""));
    assert!(!router.display_projection().dirty);

    cleanup(&path);
}

#[test]
fn codegen_language_switch_is_dirty_until_save_and_changes_output() {
    let path = temp_path("qmodel");
    let mut router = open_qmodel(&path, codegen_text());
    let output = path.parent().unwrap().join("gen/flow.txt");

    router
        .dispatch(Command::GenerateCode {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(fs::read_to_string(&output)
        .unwrap()
        .contains("impl HsmTrait for Flow"));

    router
        .dispatch(Command::SetCodegenLanguage(CodegenLanguage::C))
        .unwrap();
    assert!(router.display_projection().dirty);
    assert!(router
        .edit_projection()
        .source_text
        .contains("codegen=\"C\""));
    assert!(read_fixture(&path).contains("codegen=\"Rust\""));
    assert_eq!(
        router.shell_projection().codegen_language,
        Some(CodegenLanguage::C)
    );
    assert!(router.display_projection().codegen_status.is_none());

    router
        .dispatch(Command::Save {
            pending: Vec::new(),
        })
        .unwrap();
    assert!(read_fixture(&path).contains("codegen=\"C\""));
    assert!(!router.display_projection().dirty);

    router
        .dispatch(Command::GenerateCode {
            pending: Vec::new(),
        })
        .unwrap();
    let content = fs::read_to_string(&output).unwrap();
    assert!(content.contains("case START_SIG:"), "{content}");
    let status = router
        .display_projection()
        .codegen_status
        .expect("codegen status");
    assert!(!status.is_error, "{status:?}");
    assert!(status.message.contains("for C"), "{}", status.message);

    cleanup(&path);
}

#[test]
fn codegen_is_unavailable_for_umodel() {
    let path = temp_path("umodel");
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<umodel format="umodel-1">
    <package name="App">
        <component name="Window"/>
    </package>
</umodel>
"#;
    let mut router = open_qmodel(&path, text);
    let shell = router.shell_projection();
    assert!(!shell.can_generate);
    assert_eq!(shell.codegen_language, None);
    assert!(router.display_projection().codegen_status.is_none());

    let result = router.dispatch(Command::GenerateCode {
        pending: Vec::new(),
    });
    assert!(result.is_err());
    let status = router
        .display_projection()
        .codegen_status
        .expect("failure status");
    assert!(status.is_error);
    assert!(status.message.contains("Generate failed:"), "{}", status.message);
    assert!(router
        .dispatch(Command::SetCodegenLanguage(CodegenLanguage::C))
        .is_err());
    assert_eq!(router.shell_projection().codegen_language, None);

    cleanup(&path);
}

#[test]
fn codegen_rejects_invalid_output_path() {
    let path = temp_path("qmodel");
    let text = codegen_text().replace("gen/flow.txt", "/tmp/evil.c");
    let mut router = open_qmodel(&path, &text);

    let error = router
        .dispatch(Command::GenerateCode {
            pending: Vec::new(),
        })
        .expect_err("absolute output path must fail");
    assert!(error.contains("invalid output path"), "{error}");
    let status = router
        .display_projection()
        .codegen_status
        .expect("failure status");
    assert!(status.is_error);
    assert!(
        status.message.contains("Generate failed:"),
        "{}",
        status.message
    );
    assert!(
        status.message.contains("invalid output path"),
        "{}",
        status.message
    );

    cleanup(&path);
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
    let codegen_source = include_str!("codegen_runtime.rs");
    assert!(
        !codegen_source.contains("gpui"),
        "codegen_runtime.rs referenced GPUI"
    );
    assert!(
        codegen_source.contains("fs::write"),
        "codegen runtime owns read-only artifact writes"
    );
    let app_state = include_str!("../ui/app_state.rs");
    assert!(app_state.contains("use gpui_kit::*;"), "AppState is the GPUI bridge");
    assert!(app_state.contains("CommandRouter"), "AppState delegates only to CommandRouter");
    assert!(!app_state.contains("std::fs"), "AppState performs no direct I/O");
}
