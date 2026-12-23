use std::collections::HashSet;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::application::document_session::{DocumentSession, OutlineKind, OutlineNode};
use crate::application::model_core::ModelFormat;
use crate::ui::element_menu::{self, ElementMenuAction, ElementMenuKind};
use crate::ui::outline_drag::{OutlineDrag, OutlineDragPayload, OutlineDragPreview};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutlineEvent {
    Open { key: String, kind: OutlineKind },
    Rename { key: String },
}

pub struct OutlinePane {
    session: Entity<DocumentSession>,
    outline: Vec<OutlineNode>,
    selected: Option<String>,
    collapsed: HashSet<String>,
    drag: OutlineDrag,
    _observe: Subscription,
}

impl EventEmitter<OutlineEvent> for OutlinePane {}

impl OutlinePane {
    pub fn new(session: Entity<DocumentSession>, cx: &mut Context<Self>) -> Self {
        let outline = session.read(cx).outline();
        let observe = cx.observe(&session, |this, session, cx| {
            this.outline = session.read(cx).outline();
            if let Some(selected) = &this.selected {
                if !outline_contains(&this.outline, selected) {
                    this.selected = None;
                }
            }
            this.drag.clear();
            cx.notify();
        });
        Self {
            session,
            outline,
            selected: None,
            collapsed: HashSet::new(),
            drag: OutlineDrag::new(),
            _observe: observe,
        }
    }

    /// Update selection without emitting a navigation/Open event. Used when
    /// a rendered element selects its owning Outline node.
    pub fn set_selected(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        if self.selected == key {
            return;
        }
        self.selected = key;
        if let Some(key) = self.selected.as_deref() {
            reveal_key(&self.outline, key, &mut Vec::new(), &mut self.collapsed);
        }
        cx.notify();
    }
}

fn reveal_key(
    nodes: &[OutlineNode],
    key: &str,
    ancestors: &mut Vec<String>,
    collapsed: &mut HashSet<String>,
) -> bool {
    for node in nodes {
        if node.key == key {
            for ancestor in ancestors.iter() {
                collapsed.remove(ancestor);
            }
            return true;
        }
        ancestors.push(node.key.clone());
        let found = reveal_key(&node.children, key, ancestors, collapsed);
        ancestors.pop();
        if found {
            return true;
        }
    }
    false
}

fn outline_contains(nodes: &[OutlineNode], key: &str) -> bool {
    nodes
        .iter()
        .any(|node| node.key == key || outline_contains(&node.children, key))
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
    session: Entity<DocumentSession>,
    node: &OutlineNode,
    depth: usize,
    selected: Option<&str>,
    collapsed: &HashSet<String>,
    format: Option<ModelFormat>,
    cx: &mut Context<OutlinePane>,
) -> AnyElement {
    let has_children = !node.children.is_empty();
    let is_collapsed = collapsed.contains(&node.key);
    let is_selected = selected == Some(node.key.as_str());
    let indent = 2.0 + depth as f32 * 12.0;

    let fold_key = node.key.clone();
    let fold_slot = if has_children {
        div()
            .id(ElementId::Name(format!("outline-fold-{}", node.key).into()))
            .flex_none()
            .w(px(12.0))
            .cursor_pointer()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(if is_collapsed { "▸" } else { "▾" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.collapsed.remove(&fold_key) {
                    this.collapsed.insert(fold_key.clone());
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
    let select_key = node.key.clone();
    let select_kind = node.kind;
    let row = h_flex()
        .id(ElementId::Name(format!("outline-row-{}", node.key).into()))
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
                .id(ElementId::Name(format!("outline-node-{}", node.key).into()))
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
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected = Some(select_key.clone());
                    cx.emit(OutlineEvent::Open {
                        key: select_key.clone(),
                        kind: select_kind,
                    });
                    cx.notify();
                })),
        );

    let can_drag = format == Some(ModelFormat::QModel) && OutlineDragPayload::draggable(node.kind);
    let row = row.when(can_drag, |row| {
        let payload = OutlineDragPayload {
            key: node.key.clone(),
            label: node.label.clone(),
            kind: node.kind,
        };
        let pane = cx.entity().downgrade();
        row.on_drag(payload, move |payload, _, _, cx| {
            let payload = payload.clone();
            let _ = pane.update(cx, |pane, cx| {
                if pane.drag.begin(payload.clone()) {
                    if pane.selected.as_deref() != Some(payload.key.as_str()) {
                        pane.selected = Some(payload.key.clone());
                        cx.emit(OutlineEvent::Open {
                            key: payload.key.clone(),
                            kind: payload.kind,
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
    let target_key = node.key.clone();
    let target_kind = node.kind;
    let row = row.when(can_accept_drop, |row| {
        let drop_target_key = target_key.clone();
        let drop_target_kind = target_kind;
        row.drag_over::<OutlineDragPayload>(move |style, payload, _, cx| {
            if OutlineDragPayload::can_drop(payload.kind, drop_target_kind) {
                style.bg(cx.theme().accent)
            } else {
                style
            }
        })
        .on_drop(cx.listener(move |this, _: &OutlineDragPayload, _, cx| {
            let source_not_target = this
                .drag
                .active()
                .is_some_and(|payload| payload.key != drop_target_key);
            let accepts = this.drag.accepts_drop(drop_target_kind) && source_not_target;
            let Some(payload) = this.drag.finish() else {
                cx.notify();
                return;
            };
            if !accepts {
                cx.notify();
                return;
            }
            let source_key = payload.key;
            let target_key = drop_target_key.clone();
            let result = this.session.update(cx, |session, cx| {
                session.reparent_file_path(&source_key, &target_key, cx)
            });
            if result.is_ok() {
                this.selected = None;
            }
            cx.notify();
        }))
    });

    let row = row.context_menu({
        let menu_kind = ElementMenuKind::from_outline(format, node.kind, node.has_statechart);
        let menu_key = node.key.clone();
        let menu_session = session.clone();
        let menu_pane = cx.entity().downgrade();
        move |menu, _, _| {
            let key = menu_key.clone();
            let action_session = menu_session.clone();
            let pane = menu_pane.clone();
            element_menu::build_with(menu, menu_kind, move |action, _, cx| match action {
                ElementMenuAction::Execute(action) => {
                    action_session.update(cx, |session, cx| {
                        let _ = session.apply_element_action(&key, action, cx);
                    });
                }
                ElementMenuAction::RenamePath => {
                    let key = key.clone();
                    let _ = pane.update(cx, |_, cx| {
                        cx.emit(OutlineEvent::Rename { key: key.clone() });
                    });
                }
                ElementMenuAction::AddChoiceBranchIfElse
                | ElementMenuAction::AddChoiceBranchElse => {}
            })
        }
    });

    let mut col = v_flex().w_full().child(row);
    if has_children && !is_collapsed {
        for child in &node.children {
            col = col.child(render_model_node(
                session.clone(),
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
        let has_document = self.session.read(cx).has_document();
        let sidebar = cx.theme().sidebar;
        let radius_lg = cx.theme().radius_lg;
        let muted_foreground = cx.theme().muted_foreground;
        if !has_document {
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

        let outline = self.outline.clone();
        let selected = self.selected.clone();
        let collapsed = self.collapsed.clone();
        let format = self.session.read(cx).format();
        let session = self.session.clone();

        let mut scroll = v_flex()
            .id("outline-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_1();
        for node in &outline {
            scroll = scroll.child(render_model_node(
                session.clone(),
                node,
                0,
                selected.as_deref(),
                &collapsed,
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
