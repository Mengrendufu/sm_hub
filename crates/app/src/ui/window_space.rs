use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::*;

use crate::application::document_session::DocumentSession;
use crate::application::window_manager::{
    FloatingBounds, RenderMode, WindowContent, WindowId, WindowManager,
};
use crate::ui::render_pane::{RenderEvent, RenderPane};

const MIN_WINDOW_W: f32 = 240.0;
const MIN_WINDOW_H: f32 = 150.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowSpaceEvent {
    SelectRender { key: String },
    AddChoiceBranch { key: String, else_branch: bool },
}

impl EventEmitter<WindowSpaceEvent> for WindowSpace {}

#[derive(Clone)]
struct DragState {
    id: WindowId,
    start_pointer: Point<Pixels>,
    start_bounds: FloatingBounds,
}

#[derive(Clone, Copy, Default)]
struct ResizeEdges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

#[derive(Clone)]
struct ResizeState {
    id: WindowId,
    start_pointer: Point<Pixels>,
    start_bounds: FloatingBounds,
    edges: ResizeEdges,
}

/// Central workspace canvas hosting multiple floating windows.
/// Window collection, z-order, focus, and bounds belong to `WindowManager`;
/// only transient pointer gesture state lives here.
pub struct WindowSpace {
    manager: Entity<WindowManager>,
    session: Entity<DocumentSession>,
    editor: Entity<EditorState>,
    render_views: HashMap<WindowId, Entity<RenderPane>>,
    render_versions: HashMap<WindowId, (u64, String)>,
    render_subs: HashMap<WindowId, Subscription>,
    canvas_size: Rc<Cell<(f32, f32)>>,
    drag: Option<DragState>,
    resize: Option<ResizeState>,
    last_session_revision: u64,
    _observe: Subscription,
    _observe_session: Subscription,
    _editor_sub: Subscription,
}

impl WindowSpace {
    pub fn new(
        manager: Entity<WindowManager>,
        session: Entity<DocumentSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&manager, |_, _, cx| cx.notify());
        let observe_session = cx.observe(&session, |_, _, cx| cx.notify());
        let editor = cx.new(|cx| EditorState::new(window, cx).soft_wrap(false));
        let editor_sub = cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = editor.read(cx).value().to_string();
                this.session.update(cx, |session, cx| {
                    session.set_text(text, cx);
                });
                this.last_session_revision = this.session.read(cx).revision();
                cx.notify();
            }
        });
        let last_session_revision = session.read(cx).revision();
        Self {
            manager,
            session,
            editor,
            render_views: HashMap::new(),
            render_versions: HashMap::new(),
            render_subs: HashMap::new(),
            canvas_size: Rc::new(Cell::new((0.0, 0.0))),
            drag: None,
            resize: None,
            last_session_revision,
            _observe: observe,
            _observe_session: observe_session,
            _editor_sub: editor_sub,
        }
    }

    fn close_window(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|drag| drag.id == id) {
            self.drag = None;
        }
        if self.resize.as_ref().is_some_and(|resize| resize.id == id) {
            self.resize = None;
        }
        self.manager
            .update(cx, |manager, cx| manager.close_window(id, cx));
    }

    fn focus_window(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.manager
            .update(cx, |manager, cx| manager.focus_window(id, cx));
    }

    fn toggle_render_source(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.focus_window(id, cx);
        self.manager
            .update(cx, |manager, cx| manager.toggle_render_source(id, cx));
    }

    pub fn reset_render_selection(&mut self, cx: &mut Context<Self>) {
        for view in self.render_views.values() {
            view.update(cx, |pane, cx| pane.reset_selection(cx));
        }
    }

    pub fn clear_render_selection(&mut self, cx: &mut Context<Self>) {
        for view in self.render_views.values() {
            view.update(cx, |pane, cx| pane.clear_selection(cx));
        }
    }

    fn begin_drag(
        &mut self,
        id: WindowId,
        pointer: Point<Pixels>,
        start_bounds: FloatingBounds,
        cx: &mut Context<Self>,
    ) {
        self.resize = None;
        self.drag = Some(DragState {
            id,
            start_pointer: pointer,
            start_bounds,
        });
        self.focus_window(id, cx);
        cx.notify();
    }

    fn begin_resize(
        &mut self,
        id: WindowId,
        pointer: Point<Pixels>,
        start_bounds: FloatingBounds,
        edges: ResizeEdges,
        cx: &mut Context<Self>,
    ) {
        self.drag = None;
        self.resize = Some(ResizeState {
            id,
            start_pointer: pointer,
            start_bounds,
            edges,
        });
        self.focus_window(id, cx);
        cx.notify();
    }

    fn on_window_mouse_down(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.drag = None;
        self.resize = None;
        self.focus_window(id, cx);
    }

    fn on_pointer_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button.is_none() {
            if self.drag.take().is_some() || self.resize.take().is_some() {
                cx.notify();
            }
            return;
        }

        let (canvas_w, canvas_h) = self.canvas_size.get();

        if let Some(drag) = self.drag.clone() {
            let dx = f32::from(event.position.x - drag.start_pointer.x);
            let dy = f32::from(event.position.y - drag.start_pointer.y);
            let max_x = (canvas_w - 96.0).max(0.0);
            let max_y = (canvas_h - 28.0).max(0.0);
            let bounds = FloatingBounds {
                x: (drag.start_bounds.x + dx).clamp(0.0, max_x),
                y: (drag.start_bounds.y + dy).clamp(0.0, max_y),
                ..drag.start_bounds
            };
            self.manager.update(cx, |manager, cx| {
                manager.set_window_bounds(drag.id, bounds, cx)
            });
        } else if let Some(resize) = self.resize.clone() {
            let dw = f32::from(event.position.x - resize.start_pointer.x);
            let dh = f32::from(event.position.y - resize.start_pointer.y);
            let start = resize.start_bounds;
            let mut x = start.x;
            let mut y = start.y;
            let mut width = start.width;
            let mut height = start.height;

            if resize.edges.left {
                let right = start.x + start.width;
                let max_w = if canvas_w > 0.0 {
                    right.max(MIN_WINDOW_W)
                } else {
                    f32::MAX
                };
                width = (start.width - dw).clamp(MIN_WINDOW_W, max_w);
                x = right - width;
            } else if resize.edges.right {
                let max_w = if canvas_w > 0.0 {
                    (canvas_w - start.x).max(MIN_WINDOW_W)
                } else {
                    f32::MAX
                };
                width = (start.width + dw).clamp(MIN_WINDOW_W, max_w);
                x = start.x;
            }

            if resize.edges.top {
                let bottom = start.y + start.height;
                let max_h = if canvas_h > 0.0 {
                    bottom.max(MIN_WINDOW_H)
                } else {
                    f32::MAX
                };
                height = (start.height - dh).clamp(MIN_WINDOW_H, max_h);
                y = bottom - height;
            } else if resize.edges.bottom {
                let max_h = if canvas_h > 0.0 {
                    (canvas_h - start.y).max(MIN_WINDOW_H)
                } else {
                    f32::MAX
                };
                height = (start.height + dh).clamp(MIN_WINDOW_H, max_h);
                y = start.y;
            }

            self.manager.update(cx, |manager, cx| {
                manager.set_window_bounds(
                    resize.id,
                    FloatingBounds {
                        x,
                        y,
                        width,
                        height,
                    },
                    cx,
                );
            });
        }
    }

    fn on_pointer_up(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() || self.resize.take().is_some() {
            cx.notify();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resize_zone(
        cx: &mut Context<Self>,
        window_id: WindowId,
        suffix: &str,
        edges: ResizeEdges,
        cursor: CursorStyle,
        left: Option<f32>,
        right: Option<f32>,
        top: Option<f32>,
        bottom: Option<f32>,
        width: f32,
        height: f32,
        start_bounds: FloatingBounds,
        grip: Option<&'static str>,
    ) -> AnyElement {
        let mut zone = div()
            .id(ElementId::Name(
                format!("win-resize-{window_id}-{suffix}").into(),
            ))
            .absolute()
            .cursor(cursor)
            .w(px(width))
            .h(px(height));
        if let Some(v) = left {
            zone = zone.left(px(v));
        }
        if let Some(v) = right {
            zone = zone.right(px(v));
        }
        if let Some(v) = top {
            zone = zone.top(px(v));
        }
        if let Some(v) = bottom {
            zone = zone.bottom(px(v));
        }
        if let Some(grip) = grip {
            zone = zone
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(grip);
        }

        zone.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.begin_resize(window_id, event.position, start_bounds, edges, cx);
            }),
        )
        .into_any_element()
    }
}

fn clamp_display_bounds(bounds: FloatingBounds, canvas_w: f32, canvas_h: f32) -> FloatingBounds {
    if canvas_w <= 0.0 || canvas_h <= 0.0 {
        return bounds;
    }
    let width = bounds.width.clamp(MIN_WINDOW_W.min(canvas_w), canvas_w);
    let height = bounds.height.clamp(MIN_WINDOW_H.min(canvas_h), canvas_h);
    FloatingBounds {
        x: bounds.x.clamp(0.0, (canvas_w - 96.0).max(0.0)),
        y: bounds.y.clamp(0.0, (canvas_h - 28.0).max(0.0)),
        width,
        height,
    }
}

impl Render for WindowSpace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session_revision = self.session.read(cx).revision();
        if session_revision != self.last_session_revision {
            let text = self.session.read(cx).text().to_string();
            self.editor
                .update(cx, |state, cx| state.set_value(text, window, cx));
            self.last_session_revision = session_revision;
        }
        let has_document = self.session.read(cx).has_document();
        let (canvas_w, canvas_h) = self.canvas_size.get();
        let (windows, focused) = {
            let manager = self.manager.read(cx);
            (manager.windows().to_vec(), manager.focused_id())
        };
        let active_ids: HashSet<WindowId> = windows.iter().map(|window| window.id).collect();
        self.render_views.retain(|id, _| active_ids.contains(id));
        self.render_versions.retain(|id, _| active_ids.contains(id));
        self.render_subs.retain(|id, _| active_ids.contains(id));
        let canvas_size = self.canvas_size.clone();

        let mut canvas = div()
            .id("window-space")
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .overflow_hidden()
            .bg(cx.theme().muted)
            .on_prepaint(move |bounds, _, _| {
                canvas_size.set((f32::from(bounds.size.width), f32::from(bounds.size.height)));
            })
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.on_pointer_move(event, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.on_pointer_up(cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.drag = None;
                    this.resize = None;
                    cx.notify();
                }),
            );

        if windows.is_empty() {
            canvas = canvas.child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .top(px(16.0))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No floating windows — select a renderable part or Model source in Outline."),
            );
        }

        for window in windows {
            let bounds = clamp_display_bounds(window.bounds, canvas_w, canvas_h);
            let active = focused == Some(window.id);
            let drag_id = window.id;
            let close_id = window.id;
            let focus_id = window.id;
            let start_bounds = bounds;

            let title_bar = h_flex()
                .w_full()
                .flex_none()
                .items_center()
                .gap_1()
                .h(px(26.0))
                .px_1()
                .bg(if active {
                    cx.theme().accent
                } else {
                    cx.theme().muted
                })
                .border_b_1()
                .border_color(cx.theme().border)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    div()
                        .id(ElementId::Name(format!("win-title-{}", window.id).into()))
                        .flex_1()
                        .h_full()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .cursor_move()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                this.begin_drag(drag_id, event.position, start_bounds, cx);
                            }),
                        )
                        .child(div().truncate().child(window.title.clone())),
                )
                .child(
                    Button::new(ElementId::Name(
                        format!("win-source-toggle-{}", window.id).into(),
                    ))
                    .child("</>")
                    .tooltip(
                        if matches!(
                            window.content,
                            WindowContent::Render {
                                mode: RenderMode::Source,
                                ..
                            }
                        ) {
                            "Diagram"
                        } else {
                            "Model source"
                        },
                    )
                    .accessibility_label("Toggle model source")
                    .ghost()
                    .with_size(Size::Small)
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.toggle_render_source(focus_id, cx);
                        },
                    )),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("win-close-{}", window.id).into()))
                        .cursor_pointer()
                        .px_1()
                        .hover(|this| {
                            this.bg(cx.theme().button_danger)
                                .text_color(cx.theme().button_danger_foreground)
                        })
                        .child("×")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.close_window(close_id, cx);
                        })),
                );

            let body_content = match &window.content {
                WindowContent::Render {
                    key: _,
                    mode: RenderMode::Source,
                } => {
                    if has_document {
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .p_1()
                            .child(
                                Editor::new(&self.editor)
                                    .w_full()
                                    .h_full()
                                    .with_size(Size::Small),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .p_3()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("No document opened")
                            .into_any_element()
                    }
                }
                WindowContent::Render {
                    key,
                    mode: RenderMode::Diagram,
                } => {
                    let view = if let Some(view) = self.render_views.get(&window.id) {
                        view.clone()
                    } else {
                        let session = self.session.clone();
                        let view = cx.new(|_| RenderPane::new().with_session(session));
                        let sub =
                            cx.subscribe(
                                &view,
                                |_this, _pane, event: &RenderEvent, cx| match event {
                                    RenderEvent::Select { key } => {
                                        cx.emit(WindowSpaceEvent::SelectRender {
                                            key: key.clone(),
                                        });
                                    }
                                    RenderEvent::AddChoiceBranch { key, else_branch } => {
                                        cx.emit(WindowSpaceEvent::AddChoiceBranch {
                                            key: key.clone(),
                                            else_branch: *else_branch,
                                        });
                                    }
                                },
                            );
                        self.render_views.insert(window.id, view.clone());
                        self.render_subs.insert(window.id, sub);
                        view
                    };
                    let version = (session_revision, key.clone());
                    if self.render_versions.get(&window.id) != Some(&version) {
                        let snapshot = self.session.read(cx).render_snapshot(key);
                        view.update(cx, |pane, cx| pane.set_snapshot(snapshot, cx));
                        self.render_versions.insert(window.id, version);
                    }
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .child(view)
                        .into_any_element()
                }
            };

            let body = v_flex()
                .id(ElementId::Name(format!("float-win-{}", window.id).into()))
                .absolute()
                .left(px(bounds.x))
                .top(px(bounds.y))
                .w(px(bounds.width))
                .h(px(bounds.height))
                .bg(cx.theme().background)
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(if active {
                    cx.theme().primary
                } else {
                    cx.theme().border
                })
                .overflow_hidden()
                .occlude()
                .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.on_window_mouse_down(focus_id, cx);
                }))
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    this.on_pointer_move(event, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| this.on_pointer_up(cx)),
                )
                .child(title_bar)
                .child(body_content);

            let edge_h = (bounds.height - 28.0).max(0.0);
            let edge_w = (bounds.width - 28.0).max(0.0);
            let body = body
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "left",
                    ResizeEdges {
                        left: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeLeftRight,
                    Some(0.0),
                    None,
                    Some(14.0),
                    None,
                    6.0,
                    edge_h,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "right",
                    ResizeEdges {
                        right: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeLeftRight,
                    None,
                    Some(0.0),
                    Some(14.0),
                    None,
                    6.0,
                    edge_h,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "top",
                    ResizeEdges {
                        top: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeUpDown,
                    Some(14.0),
                    None,
                    Some(0.0),
                    None,
                    edge_w,
                    6.0,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "bottom",
                    ResizeEdges {
                        bottom: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeUpDown,
                    Some(14.0),
                    None,
                    None,
                    Some(0.0),
                    edge_w,
                    6.0,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "tl",
                    ResizeEdges {
                        left: true,
                        top: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeUpLeftDownRight,
                    Some(0.0),
                    None,
                    Some(0.0),
                    None,
                    14.0,
                    14.0,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "tr",
                    ResizeEdges {
                        right: true,
                        top: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeUpRightDownLeft,
                    None,
                    Some(0.0),
                    Some(0.0),
                    None,
                    14.0,
                    14.0,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "bl",
                    ResizeEdges {
                        left: true,
                        bottom: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeUpRightDownLeft,
                    Some(0.0),
                    None,
                    None,
                    Some(0.0),
                    14.0,
                    14.0,
                    start_bounds,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    window.id,
                    "br",
                    ResizeEdges {
                        right: true,
                        bottom: true,
                        ..Default::default()
                    },
                    CursorStyle::ResizeUpLeftDownRight,
                    None,
                    Some(0.0),
                    None,
                    Some(0.0),
                    14.0,
                    14.0,
                    start_bounds,
                    Some("◢"),
                ));

            canvas = canvas.child(body);
        }

        canvas
    }
}
