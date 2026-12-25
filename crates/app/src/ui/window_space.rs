use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::*;

use crate::ui::app_state::AppState;
use crate::application::contracts::{
    Command, FloatingBounds, NodeId, RenderMode, WindowId, WindowKind,
};
use crate::ui::editor_sync::sync_editor_text;
use crate::ui::file_editor_pane::FileEditorPane;
use crate::ui::render_pane::{RenderPane, RenderPaneEvent};

const MIN_WINDOW_W: f32 = 240.0;
const MIN_WINDOW_H: f32 = 150.0;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowSpaceEvent {
    FocusInspectorField { node: NodeId, field: String },
}

/// Central workspace canvas hosting multiple floating windows.
/// Window collection, z-order, focus, and bounds belong to `AppState`;
/// only transient pointer gesture state lives here.
pub struct WindowSpace {
    app: Entity<AppState>,
    editor: Entity<EditorState>,
    render_views: HashMap<WindowId, Entity<RenderPane>>,
    render_subscriptions: HashMap<WindowId, Subscription>,
    file_views: HashMap<WindowId, Entity<FileEditorPane>>,
    canvas_size: Rc<Cell<(f32, f32)>>,
    drag: Option<DragState>,
    resize: Option<ResizeState>,
    last_edit_revision: u64,
    _observe: Subscription,
    _editor_sub: Subscription,
}

impl EventEmitter<WindowSpaceEvent> for WindowSpace {}

impl WindowSpace {
    pub fn new(
        app: Entity<AppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        let editor = cx.new(|cx| EditorState::new(window, cx).soft_wrap(false));
        let editor_sub = cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = editor.read(cx).value().to_string();
                this.app.update(cx, |app, cx| {
                    let _ = app.dispatch(Command::SetSourceText(text), cx);
                });
                this.last_edit_revision = this.app.read(cx).edit_projection().revision;
                cx.notify();
            }
        });
        let last_edit_revision = app.read(cx).edit_projection().revision;
        Self {
            app,
            editor,
            render_views: HashMap::new(),
            render_subscriptions: HashMap::new(),
            file_views: HashMap::new(),
            canvas_size: Rc::new(Cell::new((0.0, 0.0))),
            drag: None,
            resize: None,
            last_edit_revision,
            _observe: observe,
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
        self.app.update(cx, |app, cx| {
            let _ = app.dispatch(Command::CloseWindow(id), cx);
        });
    }

    fn focus_window(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.app.update(cx, |app, cx| {
            let _ = app.dispatch(Command::FocusWindow(id), cx);
        });
    }

    fn toggle_render_source(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.app.update(cx, |app, cx| {
            let _ = app.dispatch(Command::ToggleWindowMode(id), cx);
        });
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
            self.app.update(cx, |app, cx| {
                let _ = app.dispatch(Command::SetWindowBounds(drag.id, bounds), cx);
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

            let bounds = FloatingBounds {
                x,
                y,
                width,
                height,
            };
            self.app.update(cx, |app, cx| {
                let _ = app.dispatch(Command::SetWindowBounds(resize.id, bounds), cx);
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
        let edit = self.app.read(cx).edit_projection();
        let has_document = edit.has_document;
        if edit.revision != self.last_edit_revision {
            self.last_edit_revision = edit.revision;
            self.editor.update(cx, |state, cx| {
                sync_editor_text(state, &edit.source_text, window, cx);
            });
        }
        let shell = self.app.read(cx).shell_projection();
        let (canvas_w, canvas_h) = self.canvas_size.get();
        let windows = shell.windows;
        let focused = shell.focused_window;
        let active_ids: HashSet<WindowId> =
            windows.iter().map(|window_view| window_view.id).collect();
        self.render_views.retain(|id, _| active_ids.contains(id));
        self.render_subscriptions
            .retain(|id, _| active_ids.contains(id));
        self.file_views.retain(|id, _| active_ids.contains(id));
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

        for window_view in windows {
            let bounds = clamp_display_bounds(window_view.bounds, canvas_w, canvas_h);
            let active = focused == Some(window_view.id);
            let drag_id = window_view.id;
            let close_id = window_view.id;
            let focus_id = window_view.id;
            let start_bounds = bounds;

            let mut title_bar = h_flex()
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
                        .id(ElementId::Name(format!("win-title-{}", window_view.id).into()))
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
                        .child(div().truncate().child(window_view.title.clone())),
                );
            if window_view.kind != WindowKind::File {
                title_bar = title_bar.child(
                    Button::new(ElementId::Name(
                        format!("win-source-toggle-{}", window_view.id).into(),
                    ))
                    .child("</>")
                    .tooltip(if window_view.mode == RenderMode::Source {
                        "Diagram"
                    } else {
                        "Model source"
                    })
                    .accessibility_label("Toggle model source")
                    .ghost()
                    .with_size(Size::Small)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_render_source(focus_id, cx);
                    })),
                );
            }
            title_bar = title_bar.child(
                div()
                    .id(ElementId::Name(format!("win-close-{}", window_view.id).into()))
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

            let body_content = if window_view.kind == WindowKind::File {
                let view = if let Some(view) = self.file_views.get(&window_view.id) {
                    view.clone()
                } else {
                    let app = self.app.clone();
                    let window_id = window_view.id;
                    let view = cx.new(|cx| FileEditorPane::new(app, window_id, window, cx));
                    self.file_views.insert(window_id, view.clone());
                    view
                };
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(view)
                    .into_any_element()
            } else {
                match window_view.mode {
                    RenderMode::Source => {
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
                    RenderMode::Diagram => {
                        let view = if let Some(view) = self.render_views.get(&window_view.id) {
                            view.clone()
                        } else {
                            let app = self.app.clone();
                            let window_id = window_view.id;
                            let view = cx.new(|cx| RenderPane::new(app, window_id, cx));
                            let sub = cx.subscribe_in(
                                &view,
                                window,
                                |_this, _view, event: &RenderPaneEvent, _window, cx| {
                                    let RenderPaneEvent::FocusInspectorField { node, field } =
                                        event;
                                    cx.emit(WindowSpaceEvent::FocusInspectorField {
                                        node: *node,
                                        field: field.clone(),
                                    });
                                },
                            );
                            self.render_views.insert(window_id, view.clone());
                            self.render_subscriptions.insert(window_id, sub);
                            view
                        };
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .child(view)
                            .into_any_element()
                    }
                }
            };

            let body = v_flex()
                .id(ElementId::Name(format!("float-win-{}", window_view.id).into()))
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
                    window_view.id,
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
                    window_view.id,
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
                    window_view.id,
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
                    window_view.id,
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
                    window_view.id,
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
                    window_view.id,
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
                    window_view.id,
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
                    window_view.id,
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
