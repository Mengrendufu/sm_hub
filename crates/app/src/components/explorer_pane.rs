use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplorerEvent {
    Select { id: String, label: String },
    AddPackage { parent_key: String },
    AddClass { package_key: String },
    AddAttribute { class_key: String },
    AddOperation { class_key: String },
    AddStatechart { class_key: String },
    AddFile { parent: String },
    AddFolder { parent: String },
    Delete { target: String },
    DeleteModel { key: String },
    UmlAddElement { parent_key: String, kind: String },
    UmlAddMember { interface_key: String, kind: String },
    UmlDelete { key: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Package,
    Class,
    Attribute,
    Operation,
    Statechart,
    Subsystem,
    Component,
    Interface,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub id: String,
    pub label: String,
    pub kind: Option<NodeKind>,
    pub meta: Option<String>,
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    pub fn leaf(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: None,
            meta: None,
            children: Vec::new(),
        }
    }

    pub fn branch(
        id: impl Into<String>,
        label: impl Into<String>,
        children: Vec<TreeNode>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: None,
            meta: None,
            children,
        }
    }

    pub fn typed(
        id: impl Into<String>,
        kind: NodeKind,
        label: impl Into<String>,
        meta: impl Into<String>,
        children: Vec<TreeNode>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind: Some(kind),
            meta: Some(meta.into()),
            children,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExplorerContent {
    pub has_document: bool,
    pub is_umodel: bool,
    /// Parsed model tree: package -> class -> optional SM (statechart) leaf.
    pub model: Vec<TreeNode>,
    pub files: Vec<TreeNode>,
}

pub struct ExplorerPane {
    content: ExplorerContent,
    selected: Option<String>,
    collapsed: HashSet<String>,
}

impl EventEmitter<ExplorerEvent> for ExplorerPane {}

impl ExplorerPane {
    pub fn new() -> Self {
        Self {
            content: ExplorerContent::default(),
            selected: None,
            collapsed: HashSet::new(),
        }
    }

    pub fn set_content(&mut self, content: ExplorerContent, selected: Option<String>) {
        self.content = content;
        self.selected = selected;
    }
}

fn emit_from_item(
    weak: WeakEntity<ExplorerPane>,
    event: ExplorerEvent,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, _, cx| {
        let _ = weak.update(cx, |_, cx| cx.emit(event.clone()));
    }
}

/// Context menu for the GENERATED FILES section: add entries under `parent`
/// (a folder path ending with '/', or "" for the model root) and optionally
/// delete `target` (file or folder node id).
fn files_menu(
    menu: PopupMenu,
    weak: &WeakEntity<ExplorerPane>,
    parent: &str,
    target: Option<&str>,
) -> PopupMenu {
    let mut menu = menu.item(PopupMenuItem::new("New File").on_click(emit_from_item(
        weak.clone(),
        ExplorerEvent::AddFile {
            parent: parent.to_string(),
        },
    )));
    menu = menu.item(PopupMenuItem::new("New Folder").on_click(emit_from_item(
        weak.clone(),
        ExplorerEvent::AddFolder {
            parent: parent.to_string(),
        },
    )));
    if let Some(target) = target {
        menu =
            menu.separator().item(
                PopupMenuItem::new("Delete")
                    .danger()
                    .on_click(emit_from_item(
                        weak.clone(),
                        ExplorerEvent::Delete {
                            target: target.to_string(),
                        },
                    )),
            );
    }
    menu
}

fn model_icon(kind: NodeKind) -> (&'static str, Hsla) {
    let h = |hex: u32| -> Hsla { rgb(hex).into() };
    match kind {
        NodeKind::Package => ("▣", h(0xe0b878)),
        NodeKind::Class => ("▢", h(0xa8c4dc)),
        NodeKind::Attribute => ("◇", h(0xa8d0c4)),
        NodeKind::Operation => ("ƒ", h(0xc4b4dc)),
        NodeKind::Statechart => ("◈", h(0xe0a4a4)),
        NodeKind::Subsystem => ("▤", h(0xa8c4dc)),
        NodeKind::Component => ("◫", h(0x9ab8cc)),
        NodeKind::Interface => ("◇", h(0xa8d0c4)),
    }
}

fn uml_root_menu(menu: PopupMenu, weak: &WeakEntity<ExplorerPane>) -> PopupMenu {
    let mut menu = menu;
    for (tag, label) in [
        ("package", "New Package"),
        ("subsystem", "New Subsystem"),
        ("component", "New Component"),
        ("interface", "New Interface"),
    ] {
        menu = menu.item(PopupMenuItem::new(label).on_click(emit_from_item(
            weak.clone(),
            ExplorerEvent::UmlAddElement {
                parent_key: String::new(),
                kind: tag.to_string(),
            },
        )));
    }
    menu
}

fn uml_model_menu(
    menu: PopupMenu,
    weak: &WeakEntity<ExplorerPane>,
    kind: NodeKind,
    key: &str,
) -> PopupMenu {
    let key = key.to_string();
    let children: &[(&str, &str)] = match kind {
        NodeKind::Package => &[
            ("package", "New Package"),
            ("subsystem", "New Subsystem"),
            ("component", "New Component"),
            ("interface", "New Interface"),
        ],
        NodeKind::Subsystem => &[
            ("subsystem", "New Subsystem"),
            ("component", "New Component"),
            ("interface", "New Interface"),
        ],
        NodeKind::Component => &[
            ("component", "New Component"),
            ("interface", "New Interface"),
        ],
        NodeKind::Interface => &[
            ("attribute", "New Attribute"),
            ("operation", "New Operation"),
        ],
        _ => &[],
    };
    let mut menu = menu;
    for (tag, label) in children {
        let event = if matches!(*tag, "attribute" | "operation") {
            ExplorerEvent::UmlAddMember {
                interface_key: key.clone(),
                kind: tag.to_string(),
            }
        } else {
            ExplorerEvent::UmlAddElement {
                parent_key: key.clone(),
                kind: tag.to_string(),
            }
        };
        menu = menu.item(PopupMenuItem::new(*label).on_click(emit_from_item(weak.clone(), event)));
    }
    if !children.is_empty() {
        menu = menu.separator();
    }
    let delete_label = match kind {
        NodeKind::Package => Some("Delete Package"),
        NodeKind::Subsystem => Some("Delete Subsystem"),
        NodeKind::Component => Some("Delete Component"),
        NodeKind::Interface => Some("Delete Interface"),
        NodeKind::Attribute => Some("Delete Attribute"),
        NodeKind::Operation => Some("Delete Operation"),
        _ => None,
    };
    if let Some(label) = delete_label {
        menu = menu.item(PopupMenuItem::new(label).danger().on_click(emit_from_item(
            weak.clone(),
            ExplorerEvent::UmlDelete { key },
        )));
    }
    menu
}

fn model_root_menu(menu: PopupMenu, weak: &WeakEntity<ExplorerPane>) -> PopupMenu {
    menu.item(PopupMenuItem::new("New Package").on_click(emit_from_item(
        weak.clone(),
        ExplorerEvent::AddPackage {
            parent_key: String::new(),
        },
    )))
}

fn model_menu(
    menu: PopupMenu,
    weak: &WeakEntity<ExplorerPane>,
    kind: NodeKind,
    key: &str,
) -> PopupMenu {
    let key = key.to_string();
    match kind {
        NodeKind::Package => menu
            .item(PopupMenuItem::new("New Package").on_click(emit_from_item(
                weak.clone(),
                ExplorerEvent::AddPackage {
                    parent_key: key.clone(),
                },
            )))
            .item(PopupMenuItem::new("New Class").on_click(emit_from_item(
                weak.clone(),
                ExplorerEvent::AddClass {
                    package_key: key.clone(),
                },
            )))
            .separator()
            .item(
                PopupMenuItem::new("Delete Package")
                    .danger()
                    .on_click(emit_from_item(
                        weak.clone(),
                        ExplorerEvent::DeleteModel { key },
                    )),
            ),
        NodeKind::Class => menu
            .item(PopupMenuItem::new("New Attribute").on_click(emit_from_item(
                weak.clone(),
                ExplorerEvent::AddAttribute {
                    class_key: key.clone(),
                },
            )))
            .item(PopupMenuItem::new("New Operation").on_click(emit_from_item(
                weak.clone(),
                ExplorerEvent::AddOperation {
                    class_key: key.clone(),
                },
            )))
            .item(
                PopupMenuItem::new("New Statechart").on_click(emit_from_item(
                    weak.clone(),
                    ExplorerEvent::AddStatechart {
                        class_key: key.clone(),
                    },
                )),
            )
            .separator()
            .item(
                PopupMenuItem::new("Delete Class")
                    .danger()
                    .on_click(emit_from_item(
                        weak.clone(),
                        ExplorerEvent::DeleteModel { key },
                    )),
            ),
        NodeKind::Attribute => menu.item(PopupMenuItem::new("Delete Attribute").danger().on_click(
            emit_from_item(weak.clone(), ExplorerEvent::DeleteModel { key }),
        )),
        NodeKind::Operation => menu.item(PopupMenuItem::new("Delete Operation").danger().on_click(
            emit_from_item(weak.clone(), ExplorerEvent::DeleteModel { key }),
        )),
        NodeKind::Statechart => menu.item(PopupMenuItem::new("Delete SM").danger().on_click(
            emit_from_item(weak.clone(), ExplorerEvent::DeleteModel { key }),
        )),
        _ => menu,
    }
}

fn render_model_node(
    node: &TreeNode,
    depth: usize,
    selected: Option<&str>,
    collapsed: &HashSet<String>,
    is_umodel: bool,
    cx: &mut Context<ExplorerPane>,
) -> AnyElement {
    let has_children = !node.children.is_empty();
    let is_collapsed = collapsed.contains(&node.id);
    let is_selected = selected == Some(node.id.as_str());
    let indent = 2.0 + depth as f32 * 12.0;

    let fold_id = node.id.clone();
    let fold_slot = if has_children {
        div()
            .id(ElementId::Name(format!("explorer-fold-{}", node.id).into()))
            .flex_none()
            .w(px(12.0))
            .cursor_pointer()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if is_collapsed { "▸" } else { "▾" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.collapsed.remove(&fold_id) {
                    this.collapsed.insert(fold_id.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    } else {
        div().flex_none().w(px(12.0)).into_any_element()
    };

    let (icon, icon_color) = match node.kind {
        Some(kind) => model_icon(kind),
        None => ("·", cx.theme().muted_foreground),
    };
    let select_id = node.id.clone();
    let select_label = node.label.clone();
    let row = h_flex()
        .id(ElementId::Name(format!("explorer-row-{}", node.id).into()))
        .w_full()
        .items_center()
        .gap_1()
        .pl(px(indent))
        .py(px(2.0))
        .pr_1()
        .when(is_selected, |this| this.bg(cx.theme().accent))
        .when(!is_selected, |this| {
            this.hover(|this| this.bg(cx.theme().muted))
        })
        .child(fold_slot)
        .child(
            h_flex()
                .id(ElementId::Name(format!("explorer-node-{}", node.id).into()))
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap_1()
                .cursor_pointer()
                .child(
                    div()
                        .flex_none()
                        .w(px(14.0))
                        .text_center()
                        .text_size(px(13.0))
                        .text_color(icon_color)
                        .child(icon),
                )
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_sm()
                        .child(node.label.clone()),
                )
                .when_some(node.meta.clone(), |this, meta| {
                    this.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(meta),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected = Some(select_id.clone());
                    cx.emit(ExplorerEvent::Select {
                        id: select_id.clone(),
                        label: select_label.clone(),
                    });
                    cx.notify();
                })),
        );

    let row: AnyElement = match node.kind {
        Some(
            kind @ (NodeKind::Package
            | NodeKind::Class
            | NodeKind::Attribute
            | NodeKind::Operation
            | NodeKind::Statechart
            | NodeKind::Subsystem
            | NodeKind::Component
            | NodeKind::Interface),
        ) if is_umodel
            || matches!(
                kind,
                NodeKind::Package
                    | NodeKind::Class
                    | NodeKind::Attribute
                    | NodeKind::Operation
                    | NodeKind::Statechart
            ) =>
        {
            let weak = cx.entity().downgrade();
            let key = node.id.clone();
            row.context_menu(move |menu, _, _| {
                if is_umodel {
                    uml_model_menu(menu, &weak, kind, &key)
                } else {
                    model_menu(menu, &weak, kind, &key)
                }
            })
            .into_any_element()
        }
        _ => row.into_any_element(),
    };

    let mut col = v_flex().w_full().child(row);
    if has_children && !is_collapsed {
        for child in &node.children {
            col = col.child(render_model_node(
                child,
                depth + 1,
                selected,
                collapsed,
                is_umodel,
                cx,
            ));
        }
    }
    col.into_any_element()
}

const FILE_ROW_H: f32 = 22.0;
const FILE_INDENT: f32 = 9.0;
const FILE_CONNECTOR_X: f32 = 5.0;
const FILE_FOLD_W: f32 = 10.0;
const FILE_LEAF_EXTEND: f32 = 8.0;
const FILE_LABEL_GAP: f32 = 2.0;

fn file_guide_cell(guide: bool, line: Hsla) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(FILE_INDENT))
        .h(px(FILE_ROW_H))
        .when(guide, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(FILE_CONNECTOR_X))
                    .top(px(0.0))
                    .w(px(1.0))
                    .h(px(FILE_ROW_H))
                    .bg(line),
            )
        })
}

fn file_connector_cell(is_last: bool, leaf_extend: f32, line: Hsla) -> Div {
    let w = FILE_INDENT + leaf_extend;
    let branch_w = if leaf_extend > 0.0 {
        w - FILE_CONNECTOR_X - 2.0
    } else {
        w - FILE_CONNECTOR_X
    };
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(FILE_ROW_H))
        .child(
            div()
                .absolute()
                .left(px(FILE_CONNECTOR_X))
                .top(px(0.0))
                .w(px(1.0))
                .h(px(if is_last { 11.0 } else { FILE_ROW_H }))
                .bg(line),
        )
        .child(
            div()
                .absolute()
                .left(px(FILE_CONNECTOR_X))
                .top(px(10.0))
                .w(px(branch_w))
                .h(px(1.0))
                .bg(line),
        )
}

fn render_file_node(
    node: &TreeNode,
    depth: usize,
    guides: &[bool],
    is_last: bool,
    selected: Option<&str>,
    collapsed: &HashSet<String>,
    cx: &mut Context<ExplorerPane>,
) -> AnyElement {
    let has_children = !node.children.is_empty();
    let is_collapsed = collapsed.contains(&node.id);
    let is_selected = selected == Some(node.id.as_str());
    let line = cx.theme().border;

    let fold_id = node.id.clone();
    let fold_slot = if has_children {
        div()
            .id(ElementId::Name(format!("explorer-fold-{}", node.id).into()))
            .flex_none()
            .w(px(FILE_FOLD_W))
            .cursor_pointer()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if is_collapsed { "▸" } else { "▾" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.collapsed.remove(&fold_id) {
                    this.collapsed.insert(fold_id.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    } else {
        let w = if depth > 0 { 2.0 } else { FILE_FOLD_W };
        div().flex_none().w(px(w)).into_any_element()
    };

    let select_id = node.id.clone();
    let select_label = node.label.clone();
    let mut row = h_flex()
        .id(ElementId::Name(format!("explorer-row-{}", node.id).into()))
        .w_full()
        .items_center()
        .pl(px(2.0))
        .h(px(FILE_ROW_H))
        .pr_1()
        .when(is_selected, |this| this.bg(cx.theme().accent))
        .when(!is_selected, |this| {
            this.hover(|this| this.bg(cx.theme().muted))
        });
    if depth > 0 {
        for &guide in guides {
            row = row.child(file_guide_cell(guide, line));
        }
        let leaf_extend = if has_children { 0.0 } else { FILE_LEAF_EXTEND };
        row = row.child(file_connector_cell(is_last, leaf_extend, line));
    }
    let row = row.child(fold_slot).child(
        div()
            .id(ElementId::Name(format!("explorer-node-{}", node.id).into()))
            .flex_1()
            .min_w(px(0.0))
            .pl(px(FILE_LABEL_GAP))
            .cursor_pointer()
            .text_sm()
            .truncate()
            .child(node.label.clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(select_id.clone());
                cx.emit(ExplorerEvent::Select {
                    id: select_id.clone(),
                    label: select_label.clone(),
                });
                cx.notify();
            })),
    );

    let row: AnyElement = if let Some(dir) = node.id.strip_prefix("dir:") {
        let weak = cx.entity().downgrade();
        let parent = dir.to_string();
        let target = node.id.clone();
        row.context_menu(move |menu, _, _| files_menu(menu, &weak, &parent, Some(&target)))
            .into_any_element()
    } else if let Some(file) = node.id.strip_prefix("file:") {
        let weak = cx.entity().downgrade();
        let parent = match file.rfind('/') {
            Some(i) => file[..=i].to_string(),
            None => String::new(),
        };
        let target = node.id.clone();
        row.context_menu(move |menu, _, _| files_menu(menu, &weak, &parent, Some(&target)))
            .into_any_element()
    } else {
        row.into_any_element()
    };

    let mut col = v_flex().w_full().child(row);
    if has_children && !is_collapsed {
        let mut child_guides = guides.to_vec();
        if depth > 0 {
            child_guides.push(!is_last);
        }
        let mut kids = v_flex().w_full();
        let total = node.children.len();
        for (idx, child) in node.children.iter().enumerate() {
            kids = kids.child(render_file_node(
                child,
                depth + 1,
                &child_guides,
                idx + 1 == total,
                selected,
                collapsed,
                cx,
            ));
        }
        col = col.child(kids);
    }
    col.into_any_element()
}

fn render_section(
    key: &'static str,
    title: &str,
    nodes: &[TreeNode],
    selected: Option<&str>,
    collapsed: &HashSet<String>,
    is_umodel: bool,
    cx: &mut Context<ExplorerPane>,
) -> AnyElement {
    let section_collapsed = collapsed.contains(key);
    let header = h_flex()
        .id(ElementId::Name(format!("explorer-section-{}", key).into()))
        .w_full()
        .items_center()
        .gap_1()
        .px_1()
        .py(px(2.0))
        .cursor_pointer()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(format!(
            "{} {} ({})",
            if section_collapsed { "▸" } else { "▾" },
            title,
            nodes.len()
        ))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.collapsed.remove(key) {
                this.collapsed.insert(key.to_string());
            }
            cx.notify();
        }));

    let header: AnyElement = if key == "files" {
        let weak = cx.entity().downgrade();
        header
            .context_menu(move |menu, _, _| files_menu(menu, &weak, "", None))
            .into_any_element()
    } else if key == "model" {
        let weak = cx.entity().downgrade();
        header
            .context_menu(move |menu, _, _| {
                if is_umodel {
                    uml_root_menu(menu, &weak)
                } else {
                    model_root_menu(menu, &weak)
                }
            })
            .into_any_element()
    } else {
        header.into_any_element()
    };

    let mut col = v_flex().w_full().gap_1().child(header);
    if !section_collapsed {
        if nodes.is_empty() {
            let empty = div()
                .pl(px(16.0))
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("(empty)");
            col = col.child(if key == "model" {
                let weak = cx.entity().downgrade();
                empty
                    .context_menu(move |menu, _, _| {
                        if is_umodel {
                            uml_root_menu(menu, &weak)
                        } else {
                            model_root_menu(menu, &weak)
                        }
                    })
                    .into_any_element()
            } else {
                empty.into_any_element()
            });
        } else {
            for node in nodes {
                col = col.child(if key == "files" {
                    render_file_node(node, 0, &[], true, selected, collapsed, cx)
                } else {
                    render_model_node(node, 0, selected, collapsed, is_umodel, cx)
                });
            }
        }
    }
    col.into_any_element()
}

impl Render for ExplorerPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content.clone();
        let selected = self.selected.clone();
        let collapsed = self.collapsed.clone();

        let mut scroll = v_flex()
            .id("explorer-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap_1()
            .p_2()
            .overflow_y_scroll();

        if !content.has_document {
            scroll = scroll.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No model open — use New… or Open…"),
            );
        } else {
            scroll = scroll
                .child(render_section(
                    "model",
                    "MODEL",
                    &content.model,
                    selected.as_deref(),
                    &collapsed,
                    content.is_umodel,
                    cx,
                ))
                .child(render_section(
                    "files",
                    "GENERATED FILES",
                    &content.files,
                    selected.as_deref(),
                    &collapsed,
                    false,
                    cx,
                ));
        }

        v_flex()
            .id("explorer-pane")
            .size_full()
            .w_full()
            .bg(cx.theme().background)
            .child(scroll)
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px_2()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child("MODEL OUTLINE"),
            )
    }
}
