use std::collections::HashSet;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ui::app_state::AppState;
use crate::application::contracts::{
    Command, NodeId, OutlineKind, OutlineRow, SelectionOrigin,
};
use crate::application::model_core::ModelFormat;
use crate::ui::element_menu::{self, ElementMenuAction, ElementMenuKind};
use crate::ui::outline_drag::{OutlineDrag, OutlineDragPayload, OutlineDragPreview};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutlineEvent {
    Rename { node: NodeId },
}

pub struct OutlinePane {
    app: Entity<AppState>,
    collapsed: HashSet<NodeId>,
    drag: OutlineDrag,
    _observe: Subscription,
}

impl EventEmitter<OutlineEvent> for OutlinePane {}

impl OutlinePane {
    pub fn new(app: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&app, |this, app, cx| {
            let display = app.read(cx).display_projection();
            let selected = display.selection.outline.or(display.selection.selected);
            if let Some(node) = selected {
                reveal_node(
                    &display.outline,
                    node,
                    &mut Vec::new(),
                    &mut this.collapsed,
                );
            }
            if this
                .drag
                .active()
                .is_some_and(|payload| !contains_node(&display.outline, payload.node))
            {
                this.drag.clear();
            }
            cx.notify();
        });
        Self {
            app,
            collapsed: HashSet::new(),
            drag: OutlineDrag::new(),
            _observe: observe,
        }
    }
}

fn contains_node(nodes: &[OutlineRow], node: NodeId) -> bool {
    nodes
        .iter()
        .any(|row| row.id == node || contains_node(&row.children, node))
}

fn reveal_node(
    nodes: &[OutlineRow],
    node: NodeId,
    ancestors: &mut Vec<NodeId>,
    collapsed: &mut HashSet<NodeId>,
) -> bool {
    for row in nodes {
        if row.id == node {
            for ancestor in ancestors.iter() {
                collapsed.remove(ancestor);
            }
            return true;
        }
        ancestors.push(row.id);
        let found = reveal_node(&row.children, node, ancestors, collapsed);
        ancestors.pop();
        if found {
            return true;
        }
    }
    false
}

fn outline_icon(kind: OutlineKind) -> Option<(&'static str, Hsla)> {
    let h = |hex: u32| -> Hsla { rgb(hex).into() };
    match kind {
        OutlineKind::Model => Some(("◆", h(0xd8c4a0))),
        OutlineKind::Package => Some(("▣", h(0xe0b878))),
        OutlineKind::Directory => Some(("▤", h(0xe0b878))),
        OutlineKind::File => Some(("▤", h(0xa8c4dc))),
        OutlineKind::Class => Some(("▢", h(0xa8c4dc))),
        OutlineKind::Attribute => Some(("◇", h(0xa8d0c4))),
        OutlineKind::Operation => Some(("ƒ", h(0xc4b4dc))),
        OutlineKind::Statechart => Some(("◈", h(0xe0a4a4))),
        OutlineKind::Subsystem => Some(("▤", h(0xa8c4dc))),
        OutlineKind::Component => Some(("◫", h(0x9ab8cc))),
        OutlineKind::Interface => Some(("◇", h(0xa8d0c4))),
        OutlineKind::Unknown => None,
    }
}

fn render_model_node(
    app: Entity<AppState>,
    node: &OutlineRow,
    depth: usize,
    selected: Option<NodeId>,
    collapsed: &HashSet<NodeId>,
    format: Option<ModelFormat>,
    cx: &mut Context<OutlinePane>,
) -> AnyElement {
    let has_children = !node.children.is_empty();
    let is_collapsed = collapsed.contains(&node.id);
    let is_selected = selected == Some(node.id);
    let indent = 2.0 + depth as f32 * 12.0;

    let fold_node = node.id;
    let fold_slot = if has_children {
        div()
            .id(ElementId::Name(
                format!("outline-fold-{}", node.id.0).into(),
            ))
            .flex_none()
            .w(px(12.0))
            .cursor_pointer()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if is_collapsed { "▸" } else { "▾" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.collapsed.remove(&fold_node) {
                    this.collapsed.insert(fold_node);
                }
                cx.notify();
            }))
            .into_any_element()
    } else {
        div().flex_none().w(px(12.0)).into_any_element()
    };

    let (icon, icon_color) = match outline_icon(node.kind) {
        Some((icon, color)) => (icon, color),
        None => ("·", cx.theme().muted_foreground),
    };
    let click_node = node.id;
    let click_app = app.clone();
    let row = h_flex()
        .id(ElementId::Name(
            format!("outline-row-{}", node.id.0).into(),
        ))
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
                .id(ElementId::Name(
                    format!("outline-node-{}", node.id.0).into(),
                ))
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
                .when(!node.meta.is_empty(), |this| {
                    this.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(node.meta.clone()),
                    )
                })
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    let _ = click_app.update(cx, |app, cx| {
                        app.dispatch(
                            Command::SelectNode {
                                node: click_node,
                                origin: SelectionOrigin::Outline,
                            },
                            cx,
                        )
                    });
                })),
        );

    let can_drag = format == Some(ModelFormat::QModel) && OutlineDragPayload::draggable(node.kind);
    let row = row.when(can_drag, |row| {
        let payload = OutlineDragPayload {
            node: node.id,
            label: node.label.clone(),
            kind: node.kind,
        };
        let pane = cx.entity().downgrade();
        row.on_drag(payload, move |payload, _, _, cx| {
            let payload = payload.clone();
            let _ = pane.update(cx, |pane, cx| {
                if pane.drag.begin(payload.clone()) {
                    let selected = {
                        let selection = pane.app.read(cx).display_projection().selection;
                        selection.outline.or(selection.selected)
                    };
                    if selected != Some(payload.node) {
                        let app = pane.app.clone();
                        let _ = app.update(cx, |app, cx| {
                            app.dispatch(
                                Command::SelectNode {
                                    node: payload.node,
                                    origin: SelectionOrigin::Outline,
                                },
                                cx,
                            )
                        });
                    }
                    cx.notify();
                }
            });
            cx.new(|_| OutlineDragPreview::new(payload.label.clone()))
        })
    });

    let can_accept_drop = format == Some(ModelFormat::QModel)
        && matches!(node.kind, OutlineKind::Model | OutlineKind::Directory);
    let target_node = node.id;
    let target_kind = node.kind;
    let row = row.when(can_accept_drop, |row| {
        row.drag_over::<OutlineDragPayload>(move |style, payload, _, cx| {
            if OutlineDragPayload::can_drop(payload.kind, target_kind) {
                style.bg(cx.theme().accent)
            } else {
                style
            }
        })
        .on_drop(cx.listener(move |this, _: &OutlineDragPayload, _, cx| {
            let source_not_target = this
                .drag
                .active()
                .is_some_and(|payload| payload.node != target_node);
            let accepts = this.drag.accepts_drop(target_kind) && source_not_target;
            let Some(payload) = this.drag.finish() else {
                cx.notify();
                return;
            };
            if !accepts {
                cx.notify();
                return;
            }
            let source = payload.node;
            let app = this.app.clone();
            let _ = app.update(cx, |app, cx| {
                app.dispatch(
                    Command::ReparentFile {
                        source,
                        target: target_node,
                    },
                    cx,
                )
            });
            cx.notify();
        }))
    });

    let row = row.context_menu({
        let menu_kind = ElementMenuKind::from_outline(format, node.kind, node.has_statechart);
        let menu_node = node.id;
        let menu_app = app.clone();
        let menu_pane = cx.entity().downgrade();
        move |menu, _, _| {
            let node = menu_node;
            let app = menu_app.clone();
            let pane = menu_pane.clone();
            element_menu::build_with(menu, menu_kind, move |action, _, cx| match action {
                ElementMenuAction::Execute(action) => {
                    let _ = app.update(cx, |app, cx| {
                        app.dispatch(Command::ApplyElementAction { node, action }, cx)
                    });
                }
                ElementMenuAction::RenamePath => {
                    let _ = pane.update(cx, |_, cx| {
                        cx.emit(OutlineEvent::Rename { node });
                    });
                }
                ElementMenuAction::AddChoiceBranchIfElse => {
                    let _ = app.update(cx, |app, cx| {
                        app.dispatch(
                            Command::AddChoiceBranch {
                                node,
                                else_branch: false,
                            },
                            cx,
                        )
                    });
                }
                ElementMenuAction::AddChoiceBranchElse => {
                    let _ = app.update(cx, |app, cx| {
                        app.dispatch(
                            Command::AddChoiceBranch {
                                node,
                                else_branch: true,
                            },
                            cx,
                        )
                    });
                }
            })
        }
    });

    let mut col = v_flex().w_full().child(row);
    if has_children && !is_collapsed {
        for child in &node.children {
            col = col.child(render_model_node(
                app.clone(),
                child,
                depth + 1,
                selected,
                collapsed,
                format,
                cx,
            ));
        }
    }
    col.into_any_element()
}

impl Render for OutlinePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let display = self.app.read(cx).display_projection();
        let sidebar = cx.theme().sidebar;
        let radius_lg = cx.theme().radius_lg;
        let muted_foreground = cx.theme().muted_foreground;
        if !display.has_document {
            return v_flex().size_full().bg(sidebar).rounded(radius_lg).child(
                v_flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .p_2()
                    .text_sm()
                    .text_color(muted_foreground)
                    .child("No model open — use New… or Open…"),
            );
        }

        let selected = display.selection.outline.or(display.selection.selected);
        let format = display.format;
        let app = self.app.clone();
        let mut scroll = v_flex()
            .id("outline-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_1();
        for node in &display.outline {
            scroll = scroll.child(render_model_node(
                app.clone(),
                node,
                0,
                selected,
                &self.collapsed,
                format,
                cx,
            ));
        }

        v_flex()
            .size_full()
            .bg(sidebar)
            .rounded(radius_lg)
            .child(scroll)
    }
}
