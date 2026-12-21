use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::components::file_editor_pane::FileEditorPane;
use crate::components::hsm_diagram_pane::{HsmDiagramPane, HsmEvent};
use crate::components::uml_diagram_pane::{UmlAction, UmlDiagramPane, UmlEvent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowSpaceEvent {
    Select(String),
    ToggleFold(String),
    Delete(String),
    AddTopState(String),
    SetTopInitial { key: String, target: String },
    UmlAction { key: String, action: UmlAction },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatKind {
    Sm,
    File,
    Uml,
}

#[derive(Clone)]
struct FloatWindow {
    id: String,
    kind: FloatKind,
    /// Statechart key for FloatKind::Sm, file path for FloatKind::File.
    key: String,
    title: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone)]
struct DragState {
    id: String,
    start_pointer: Point<Pixels>,
    start_x: f32,
    start_y: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct ResizeEdges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

#[derive(Clone)]
struct ResizeState {
    id: String,
    start_pointer: Point<Pixels>,
    start_x: f32,
    start_y: f32,
    start_w: f32,
    start_h: f32,
    edges: ResizeEdges,
}

/// Middle "window space": hosts one floating window per projected state machine
/// (SM) and per opened generated-file editor. Content stays in its own component
/// entities; this component only owns window chrome (z-order, focus, drag,
/// resize, close).
pub struct WindowSpace {
    sm_views: HashMap<String, Entity<HsmDiagramPane>>,
    file_views: HashMap<String, Entity<FileEditorPane>>,
    uml_views: HashMap<String, Entity<UmlDiagramPane>>,
    windows: Vec<FloatWindow>,
    focused: Option<String>,
    drag: Option<DragState>,
    resize: Option<ResizeState>,
    cascade: usize,
    canvas_size: Rc<Cell<(f32, f32)>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<WindowSpaceEvent> for WindowSpace {}

impl WindowSpace {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            sm_views: HashMap::new(),
            file_views: HashMap::new(),
            uml_views: HashMap::new(),
            windows: Vec::new(),
            focused: None,
            drag: None,
            resize: None,
            cascade: 0,
            canvas_size: Rc::new(Cell::new((0.0, 0.0))),
            _subs: Vec::new(),
        }
    }

    pub fn sm_views(&self) -> Vec<(String, Entity<HsmDiagramPane>)> {
        self.sm_views
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn next_pos(&mut self) -> (f32, f32) {
        let step = (self.cascade % 6) as f32;
        self.cascade += 1;
        (48.0 + step * 26.0, 48.0 + step * 22.0)
    }

    pub fn clear_windows(&mut self, cx: &mut Context<Self>) {
        self.windows.clear();
        self.sm_views.clear();
        self.file_views.clear();
        self.uml_views.clear();
        self._subs.clear();
        self.focused = None;
        self.drag = None;
        self.resize = None;
        cx.notify();
    }

    pub fn reset_for_document(&mut self, sms: &[(String, String)], cx: &mut Context<Self>) {
        self.windows.clear();
        self.sm_views.clear();
        self.file_views.clear();
        self.uml_views.clear();
        self._subs.clear();
        self.drag = None;
        self.resize = None;
        self.cascade = 0;

        for (id, title) in sms {
            let view = cx.new(|_| HsmDiagramPane::new());
            let sub = cx.subscribe(&view, |_this, _, event: &HsmEvent, cx| match event {
                HsmEvent::Select(key) => cx.emit(WindowSpaceEvent::Select(key.clone())),
                HsmEvent::ToggleFold(key) => cx.emit(WindowSpaceEvent::ToggleFold(key.clone())),
                HsmEvent::Delete(key) => cx.emit(WindowSpaceEvent::Delete(key.clone())),
                HsmEvent::AddTopState(key) => cx.emit(WindowSpaceEvent::AddTopState(key.clone())),
                HsmEvent::SetTopInitial { key, target } => {
                    cx.emit(WindowSpaceEvent::SetTopInitial {
                        key: key.clone(),
                        target: target.clone(),
                    })
                }
            });
            self._subs.push(sub);
            self.sm_views.insert(id.clone(), view);
            let (x, y) = self.next_pos();
            self.windows.push(FloatWindow {
                id: format!("sm:{}", id),
                kind: FloatKind::Sm,
                key: id.clone(),
                title: title.clone(),
                x,
                y,
                w: 440.0,
                h: 320.0,
            });
        }
        self.focused = self.windows.last().map(|w| w.id.clone());
        cx.notify();
    }

    pub fn ensure_sm_window(&mut self, id: &str, title: &str, cx: &mut Context<Self>) {
        if !self.sm_views.contains_key(id) {
            let view = cx.new(|_| HsmDiagramPane::new());
            let sub = cx.subscribe(&view, |_this, _, event: &HsmEvent, cx| match event {
                HsmEvent::Select(key) => cx.emit(WindowSpaceEvent::Select(key.clone())),
                HsmEvent::ToggleFold(key) => cx.emit(WindowSpaceEvent::ToggleFold(key.clone())),
                HsmEvent::Delete(key) => cx.emit(WindowSpaceEvent::Delete(key.clone())),
                HsmEvent::AddTopState(key) => cx.emit(WindowSpaceEvent::AddTopState(key.clone())),
                HsmEvent::SetTopInitial { key, target } => {
                    cx.emit(WindowSpaceEvent::SetTopInitial {
                        key: key.clone(),
                        target: target.clone(),
                    })
                }
            });
            self._subs.push(sub);
            self.sm_views.insert(id.to_string(), view);
        }
        let win_id = format!("sm:{}", id);
        if let Some(win) = self.windows.iter_mut().find(|w| w.id == win_id) {
            win.title = title.to_string();
        } else {
            let (x, y) = self.next_pos();
            self.windows.push(FloatWindow {
                id: win_id.clone(),
                kind: FloatKind::Sm,
                key: id.to_string(),
                title: title.to_string(),
                x,
                y,
                w: 440.0,
                h: 320.0,
            });
        }
        self.bring_to_front(&win_id, cx);
        cx.notify();
    }

    pub fn uml_view(&self) -> Option<Entity<UmlDiagramPane>> {
        self.uml_views.get("uml").cloned()
    }

    pub fn reset_for_umodel(&mut self, title: &str, cx: &mut Context<Self>) {
        self.windows.clear();
        self.sm_views.clear();
        self.file_views.clear();
        self.uml_views.clear();
        self._subs.clear();
        self.drag = None;
        self.resize = None;
        self.cascade = 0;

        let view = cx.new(|_| UmlDiagramPane::new());
        let sub = cx.subscribe(&view, |_this, _, event: &UmlEvent, cx| match event {
            UmlEvent::Select(key) => cx.emit(WindowSpaceEvent::Select(key.clone())),
            UmlEvent::ToggleFold(key) => cx.emit(WindowSpaceEvent::ToggleFold(key.clone())),
            UmlEvent::Action { key, action } => cx.emit(WindowSpaceEvent::UmlAction {
                key: key.clone(),
                action: action.clone(),
            }),
        });
        self._subs.push(sub);
        self.uml_views.insert("uml".to_string(), view);
        let (x, y) = self.next_pos();
        self.windows.push(FloatWindow {
            id: "uml".to_string(),
            kind: FloatKind::Uml,
            key: "uml".to_string(),
            title: title.to_string(),
            x,
            y,
            w: 520.0,
            h: 420.0,
        });
        self.focused = Some("uml".to_string());
        cx.notify();
    }

    pub fn ensure_uml_window(&mut self, title: &str, cx: &mut Context<Self>) {
        if !self.uml_views.contains_key("uml") {
            let view = cx.new(|_| UmlDiagramPane::new());
            let sub = cx.subscribe(&view, |_this, _, event: &UmlEvent, cx| match event {
                UmlEvent::Select(key) => cx.emit(WindowSpaceEvent::Select(key.clone())),
                UmlEvent::ToggleFold(key) => cx.emit(WindowSpaceEvent::ToggleFold(key.clone())),
                UmlEvent::Action { key, action } => cx.emit(WindowSpaceEvent::UmlAction {
                    key: key.clone(),
                    action: action.clone(),
                }),
            });
            self._subs.push(sub);
            self.uml_views.insert("uml".to_string(), view);
        }
        if let Some(win) = self.windows.iter_mut().find(|w| w.id == "uml") {
            win.title = title.to_string();
        } else {
            let (x, y) = self.next_pos();
            self.windows.push(FloatWindow {
                id: "uml".to_string(),
                kind: FloatKind::Uml,
                key: "uml".to_string(),
                title: title.to_string(),
                x,
                y,
                w: 520.0,
                h: 420.0,
            });
        }
        self.bring_to_front("uml", cx);
        cx.notify();
    }

    pub fn bring_to_front(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pos) = self.windows.iter().position(|w| w.id == id) else {
            return;
        };
        let already_top = pos + 1 == self.windows.len() && self.focused.as_deref() == Some(id);
        if already_top {
            return;
        }
        let win = self.windows.remove(pos);
        self.windows.push(win);
        self.focused = Some(id.to_string());
        cx.notify();
    }

    pub fn ensure_file_window(
        &mut self,
        path: &str,
        content: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = format!("file:{}", path);
        if !self.file_views.contains_key(path) {
            let view = cx.new(|cx| FileEditorPane::new(window, cx));
            view.update(cx, |pane, cx| {
                pane.set_file(path, content, window, cx);
            });
            self.file_views.insert(path.to_string(), view);
        } else if let Some(view) = self.file_views.get(path) {
            view.update(cx, |pane, cx| {
                pane.set_file(path, content, window, cx);
            });
        }
        if !self.windows.iter().any(|w| w.id == id) {
            let (x, y) = self.next_pos();
            self.windows.push(FloatWindow {
                id: id.clone(),
                kind: FloatKind::File,
                key: path.to_string(),
                title: format!("file — {}", path),
                x,
                y,
                w: 440.0,
                h: 230.0,
            });
        }
        self.bring_to_front(&id, cx);
        cx.notify();
    }

    pub fn remove_file_views_under(&mut self, path: &str, is_dir: bool, cx: &mut Context<Self>) {
        let prefix = path.trim_end_matches('/').to_string();
        let matches = |p: &str| {
            if is_dir {
                p.trim_end_matches('/') == prefix || p.starts_with(&format!("{}/", prefix))
            } else {
                p == path
            }
        };
        self.file_views.retain(|p, _| !matches(p));
        self.windows
            .retain(|w| !(w.kind == FloatKind::File && matches(&w.key)));
        if let Some(drag) = &self.drag {
            if !self.windows.iter().any(|w| w.id == drag.id) {
                self.drag = None;
            }
        }
        if let Some(resize) = &self.resize {
            if !self.windows.iter().any(|w| w.id == resize.id) {
                self.resize = None;
            }
        }
        if let Some(focused) = &self.focused {
            if !self.windows.iter().any(|w| &w.id == focused) {
                self.focused = self.windows.last().map(|w| w.id.clone());
            }
        }
        cx.notify();
    }

    pub fn remove_sm_view(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.sm_views.remove(id).is_none() {
            return;
        }
        let win_id = format!("sm:{}", id);
        self.windows.retain(|w| w.id != win_id);
        if self.focused.as_deref() == Some(win_id.as_str()) {
            self.focused = self.windows.last().map(|w| w.id.clone());
        }
        if self.drag.as_ref().map(|d| d.id == win_id).unwrap_or(false) {
            self.drag = None;
        }
        if self
            .resize
            .as_ref()
            .map(|r| r.id == win_id)
            .unwrap_or(false)
        {
            self.resize = None;
        }
        cx.notify();
    }

    pub fn close_window(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(pos) = self.windows.iter().position(|w| w.id == id) else {
            return;
        };
        self.windows.remove(pos);
        if self.focused.as_deref() == Some(id) {
            self.focused = self.windows.last().map(|w| w.id.clone());
        }
        if self.drag.as_ref().map(|d| d.id == id).unwrap_or(false) {
            self.drag = None;
        }
        if self.resize.as_ref().map(|r| r.id == id).unwrap_or(false) {
            self.resize = None;
        }
        cx.notify();
    }

    fn on_pointer_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if ev.pressed_button.is_none() {
            if self.drag.take().is_some() || self.resize.take().is_some() {
                cx.notify();
            }
            return;
        }
        let (cw, ch) = self.canvas_size.get();
        if let Some(drag) = self.drag.clone() {
            let dx = f32::from(ev.position.x - drag.start_pointer.x);
            let dy = f32::from(ev.position.y - drag.start_pointer.y);
            if let Some(win) = self.windows.iter_mut().find(|w| w.id == drag.id) {
                let max_x = (cw - 96.0).max(0.0);
                let max_y = (ch - 28.0).max(0.0);
                win.x = (drag.start_x + dx).clamp(0.0, max_x);
                win.y = (drag.start_y + dy).clamp(0.0, max_y);
            }
            cx.notify();
        } else if let Some(resize) = self.resize.clone() {
            const MIN_W: f32 = 240.0;
            const MIN_H: f32 = 150.0;
            let dw = f32::from(ev.position.x - resize.start_pointer.x);
            let dh = f32::from(ev.position.y - resize.start_pointer.y);
            if let Some(win) = self.windows.iter_mut().find(|w| w.id == resize.id) {
                if resize.edges.left {
                    let right = resize.start_x + resize.start_w;
                    let max_w = if cw > 0.0 { right.max(MIN_W) } else { f32::MAX };
                    let w = (resize.start_w - dw).clamp(MIN_W, max_w);
                    win.w = w;
                    win.x = right - w;
                } else if resize.edges.right {
                    let max_w = if cw > 0.0 {
                        (cw - resize.start_x).max(MIN_W)
                    } else {
                        f32::MAX
                    };
                    win.w = (resize.start_w + dw).clamp(MIN_W, max_w);
                    win.x = resize.start_x;
                } else {
                    win.w = resize.start_w;
                    win.x = resize.start_x;
                }

                if resize.edges.top {
                    let bottom = resize.start_y + resize.start_h;
                    let max_h = if ch > 0.0 {
                        bottom.max(MIN_H)
                    } else {
                        f32::MAX
                    };
                    let h = (resize.start_h - dh).clamp(MIN_H, max_h);
                    win.h = h;
                    win.y = bottom - h;
                } else if resize.edges.bottom {
                    let max_h = if ch > 0.0 {
                        (ch - resize.start_y).max(MIN_H)
                    } else {
                        f32::MAX
                    };
                    win.h = (resize.start_h + dh).clamp(MIN_H, max_h);
                    win.y = resize.start_y;
                } else {
                    win.h = resize.start_h;
                    win.y = resize.start_y;
                }
            }
            cx.notify();
        }
    }

    fn on_pointer_up(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() || self.resize.take().is_some() {
            cx.notify();
        }
    }

    fn on_window_mouse_down(&mut self, id: &str, cx: &mut Context<Self>) {
        self.drag = None;
        self.resize = None;
        self.bring_to_front(id, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn resize_zone(
        cx: &mut Context<Self>,
        win_id: &str,
        suffix: &str,
        edges: ResizeEdges,
        cursor: CursorStyle,
        left: Option<f32>,
        right: Option<f32>,
        top: Option<f32>,
        bottom: Option<f32>,
        width: f32,
        height: f32,
        start_x: f32,
        start_y: f32,
        start_w: f32,
        start_h: f32,
        grip: Option<&'static str>,
    ) -> AnyElement {
        let mut zone = div()
            .id(ElementId::Name(
                format!("win-resize-{}-{}", suffix, win_id).into(),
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
        if let Some(g) = grip {
            zone = zone
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(g);
        }
        let id = win_id.to_string();
        zone.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.resize = Some(ResizeState {
                    id: id.clone(),
                    start_pointer: ev.position,
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    edges,
                });
                cx.notify();
            }),
        )
        .into_any_element()
    }
}

impl Render for WindowSpace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (cw, ch) = self.canvas_size.get();
        if cw > 0.0 && ch > 0.0 {
            for win in &mut self.windows {
                win.x = win.x.clamp(0.0, (cw - 96.0).max(0.0));
                win.y = win.y.clamp(0.0, (ch - 28.0).max(0.0));
                win.w = win.w.clamp(240.0_f32.min(cw), cw);
                win.h = win.h.clamp(150.0_f32.min(ch), ch);
            }
        }
        let canvas_size = self.canvas_size.clone();
        let mut canvas = div()
            .id("window-space")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(cx.theme().muted)
            .on_prepaint(move |bounds, _, _| {
                canvas_size.set((f32::from(bounds.size.width), f32::from(bounds.size.height)));
            })
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                this.on_pointer_move(ev, cx);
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

        let focused = self.focused.clone();
        let windows = self.windows.clone();
        if windows.is_empty() {
            canvas = canvas.child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .top(px(16.0))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No windows open — open an SM or file node from the model outline."),
            );
        }

        for w in windows {
            let active = focused.as_deref() == Some(w.id.as_str());
            let content: AnyElement = match w.kind {
                FloatKind::Sm => self
                    .sm_views
                    .get(&w.key)
                    .map(|view| view.clone().into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
                FloatKind::File => self
                    .file_views
                    .get(&w.key)
                    .map(|view| view.clone().into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
                FloatKind::Uml => self
                    .uml_views
                    .get(&w.key)
                    .map(|view| view.clone().into_any_element())
                    .unwrap_or_else(|| div().into_any_element()),
            };

            let drag_id = w.id.clone();
            let body_focus_id = w.id.clone();
            let start_x = w.x;
            let start_y = w.y;
            let close_id = w.id.clone();
            let start_w = w.w;
            let start_h = w.h;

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
                        .id(ElementId::Name(format!("win-title-{}", w.id).into()))
                        .flex_1()
                        .h_full()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .cursor_move()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                this.drag = Some(DragState {
                                    id: drag_id.clone(),
                                    start_pointer: ev.position,
                                    start_x,
                                    start_y,
                                });
                                cx.notify();
                            }),
                        )
                        .child(div().truncate().child(w.title.clone())),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("win-close-{}", w.id).into()))
                        .cursor_pointer()
                        .px_1()
                        .hover(|this| {
                            this.bg(cx.theme().button_danger)
                                .text_color(cx.theme().button_danger_foreground)
                        })
                        .child("×")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.close_window(&close_id, cx);
                        })),
                );

            let body = v_flex()
                .id(ElementId::Name(format!("float-win-{}", w.id).into()))
                .absolute()
                .left(px(w.x))
                .top(px(w.y))
                .w(px(w.w))
                .h(px(w.h))
                .bg(cx.theme().background)
                .border_1()
                .border_color(if active {
                    cx.theme().primary
                } else {
                    cx.theme().border
                })
                .overflow_hidden()
                .occlude()
                .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.on_window_mouse_down(&body_focus_id, cx);
                }))
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    this.on_pointer_move(ev, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| this.on_pointer_up(cx)),
                )
                .child(title_bar)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .child(content),
                )
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    (w.h - 28.0).max(0.0),
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    (w.h - 28.0).max(0.0),
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    (w.w - 28.0).max(0.0),
                    6.0,
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    (w.w - 28.0).max(0.0),
                    6.0,
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    None,
                ))
                .child(Self::resize_zone(
                    cx,
                    &w.id,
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
                    start_x,
                    start_y,
                    start_w,
                    start_h,
                    Some("◢"),
                ));

            canvas = canvas.child(body);
        }

        canvas
    }
}
