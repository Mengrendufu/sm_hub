use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{ResizeHandleContext, ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, Size, TitleBar, h_flex, h_resizable, resizable_panel,
    v_flex,
};
use gpui_kit::*;

use crate::application::document_session::{DocumentSession, OutlineKind};
use crate::application::files_ops::FilesOps;
use crate::application::input_router::{InputRouter, UiAction};
use crate::application::model_core::ModelFormat;
use crate::application::window_manager::WindowManager;

use super::action_bar::ActionBar;
use super::inspector_pane::InspectorPane;
use super::outline_pane::{OutlineEvent, OutlinePane};
use super::status_bar::StatusBar;
use super::window_space::{WindowSpace, WindowSpaceEvent};

fn dock_resize_handle_appearance() -> ResizeHandleRenderer {
    Rc::new(
        |handle: &ResizeHandleContext, _window: &mut Window, cx: &mut App| {
            let indicator = match handle.state() {
                ResizeHandleState::Idle => None,
                ResizeHandleState::Hovered => Some((px(20.0), 0.35)),
                ResizeHandleState::Pressed => Some((px(28.0), 0.6)),
                ResizeHandleState::Dragging => Some((px(44.0), 0.9)),
            };
            let horizontal = handle.axis() == Axis::Horizontal;
            let mut line = if horizontal {
                div().flex_none().w(px(1.0)).h_full().flex().items_center()
            } else {
                div()
                    .flex_none()
                    .w_full()
                    .h(px(1.0))
                    .flex()
                    .flex_col()
                    .items_center()
            };
            if let Some((length, opacity)) = indicator {
                let pill = if horizontal {
                    div().w(px(3.0)).h(length).ml(px(-1.0))
                } else {
                    div().h(px(3.0)).w(length).mt(px(-1.0))
                };
                line = line.child(
                    pill.rounded_full()
                        .bg(cx.theme().muted_foreground)
                        .opacity(opacity),
                );
            }
            Some(line.into_any_element())
        },
    )
}

/// Root window component: owns the title bar, action bar, fixed docks, document session, and window space.
pub struct RootView {
    action_bar: Entity<ActionBar>,
    session: Entity<DocumentSession>,
    window_manager: Entity<WindowManager>,
    outline: Entity<OutlinePane>,
    window_space: Entity<WindowSpace>,
    inspector: Entity<InspectorPane>,
    status_bar: Entity<StatusBar>,
    focus_handle: FocusHandle,
    _outline_sub: Subscription,
    _window_space_sub: Subscription,
}

impl RootView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let action_bar = cx.new(|cx| ActionBar::new(window, cx));
        let session = cx.new(|_| DocumentSession::new());
        let window_manager = cx.new(|cx| WindowManager::new(cx));
        let outline = cx.new(|cx| OutlinePane::new(session.clone(), cx));
        let window_space =
            cx.new(|cx| WindowSpace::new(window_manager.clone(), session.clone(), window, cx));
        let inspector = cx.new(|cx| InspectorPane::new(session.clone(), cx));
        let status_bar = cx.new(|cx| StatusBar::new(session.clone(), cx));
        let outline_sub = cx.subscribe_in(
            &outline,
            window,
            |this, _, event: &OutlineEvent, _window, cx| {
                let OutlineEvent::Open { key, kind } = event;
                let key = key.clone();
                let kind = *kind;
                let open_render = match this.session.read(cx).format() {
                    Some(ModelFormat::QModel) => kind == OutlineKind::Statechart,
                    _ => true,
                };
                this.inspector
                    .update(cx, |pane, cx| pane.set_selected(Some(key.clone()), cx));
                if !open_render {
                    return;
                }
                let title = this
                    .session
                    .read(cx)
                    .render_title(&key)
                    .unwrap_or_else(|| "model".to_string());
                let size_hint =
                    if matches!(this.session.read(cx).format(), Some(ModelFormat::UModel)) {
                        (520.0, 420.0)
                    } else {
                        (440.0, 320.0)
                    };
                this.window_manager.update(cx, |manager, cx| {
                    manager.open_render(key, title, size_hint, cx);
                });
                this.window_space.update(cx, |space, cx| {
                    space.reset_render_selection(cx);
                });
            },
        );
        let window_space_sub = cx.subscribe_in(
            &window_space,
            window,
            |this, _, event: &WindowSpaceEvent, _window, cx| {
                let WindowSpaceEvent::SelectRender { key } = event;
                let key = key.clone();
                let outline_key = this.session.read(cx).outline_key_for_render_key(&key);
                let inspector_key = this
                    .session
                    .read(cx)
                    .selection_info(&key)
                    .is_some()
                    .then(|| key.clone());
                this.outline
                    .update(cx, |pane, cx| pane.set_selected(outline_key, cx));
                this.inspector
                    .update(cx, |pane, cx| pane.set_selected(inspector_key, cx));
            },
        );

        let poll_session = session.clone();
        cx.spawn(async move |_this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                poll_session.update(cx, |session, cx| session.poll_external(cx));
            }
        })
        .detach();

        Self {
            action_bar,
            session,
            window_manager,
            outline,
            window_space,
            inspector,
            status_bar,
            focus_handle,
            _outline_sub: outline_sub,
            _window_space_sub: window_space_sub,
        }
    }

    fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::open_model(cx);
        let session = self.session.clone();
        let manager = self.window_manager.clone();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let (opened, initial) = session.update(cx, |session, cx| {
                    let opened = session.open(path, cx);
                    let initial = opened.as_ref().ok().and_then(|_| {
                        session.initial_render_key().map(|key| {
                            let title = session
                                .render_title(&key)
                                .unwrap_or_else(|| "model".to_string());
                            (key, title)
                        })
                    });
                    (opened, initial)
                });
                if opened.is_ok() {
                    let _ = manager.update(cx, |manager, cx| manager.clear_windows(cx));
                    if let Some((key, title)) = initial {
                        let _ = manager.update(cx, |manager, cx| {
                            manager.open_render(key, title, (520.0, 420.0), cx);
                        });
                    }
                }
            }
            Ok(None) => {}
            Err(error) => {
                let _ = session.update(cx, |session, cx| {
                    session.set_error(format!("Open error: {error}"), cx)
                });
            }
        })
        .detach();
    }

    fn prompt_new(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::new_model(cx);
        let session = self.session.clone();
        let manager = self.window_manager.clone();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let initial = session.update(cx, |session, cx| {
                    session.new_at(path, cx);
                    session.initial_render_key().map(|key| {
                        let title = session
                            .render_title(&key)
                            .unwrap_or_else(|| "model".to_string());
                        (key, title)
                    })
                });
                let _ = manager.update(cx, |manager, cx| manager.clear_windows(cx));
                if let Some((key, title)) = initial {
                    let _ = manager.update(cx, |manager, cx| {
                        manager.open_render(key, title, (520.0, 420.0), cx);
                    });
                }
            }
            Ok(None) => {}
            Err(error) => {
                let _ = session.update(cx, |session, cx| {
                    session.set_error(format!("New error: {error}"), cx)
                });
            }
        })
        .detach();
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let radii = gpui_kit::component::window_corner_radii(window, cx);
        let open = Button::new("titlebar-open")
            .icon(IconName::FolderOpen)
            .tooltip("Open")
            .accessibility_label("Open")
            .ghost()
            .with_size(Size::Small)
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.prompt_open(cx)));
        let new = Button::new("titlebar-new")
            .icon(IconName::Plus)
            .tooltip("New")
            .accessibility_label("New")
            .ghost()
            .with_size(Size::Small)
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.prompt_new(cx)));

        v_flex()
            .size_full()
            .bg(theme.background)
            .rounded_tl(radii.top_left)
            .rounded_tr(radii.top_right)
            .rounded_bl(radii.bottom_left)
            .rounded_br(radii.bottom_right)
            .text_color(theme.foreground)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if let Some(action) = InputRouter::resolve_key(event) {
                    match action {
                        UiAction::Save => {
                            let _ = this.session.update(cx, |session, cx| session.save(cx));
                        }
                        UiAction::ClearFocus => {
                            this.window_space
                                .update(cx, |space, cx| space.clear_render_selection(cx));
                            this.outline
                                .update(cx, |pane, cx| pane.set_selected(None, cx));
                            this.inspector
                                .update(cx, |pane, cx| pane.set_selected(None, cx));
                        }
                        UiAction::Undo | UiAction::Redo => {}
                    }
                    cx.stop_propagation();
                }
            }))
            .child(
                TitleBar::new().child(
                    div()
                        .relative()
                        .w_full()
                        .h_full()
                        .child(
                            h_flex()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .w(px(64.0))
                                .occlude()
                                .items_center()
                                .gap_1()
                                .child(open)
                                .child(new),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .h_full()
                                .items_center()
                                .justify_center()
                                .pl(px(90.0))
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("smodel"),
                        ),
                ),
            )
            .child(self.action_bar.clone())
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .bg(theme.muted)
                    .child(
                        h_resizable("workspace-main-split")
                            .with_handle_appearance(dock_resize_handle_appearance())
                            .child(
                                resizable_panel().size(px(200.0)).fixed().child(
                                    div().size_full().p(px(8.0)).child(self.outline.clone()),
                                ),
                            )
                            .child(resizable_panel().child(self.window_space.clone()))
                            .child(
                                resizable_panel().size(px(260.0)).fixed().child(
                                    div().size_full().p(px(8.0)).child(self.inspector.clone()),
                                ),
                            ),
                    ),
            )
            .child(self.status_bar.clone())
    }
}
