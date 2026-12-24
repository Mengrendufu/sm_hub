use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::assets::IconName as AssetIconName;
use gpui_kit::base::{ResizeHandleContext, ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, Size, TitleBar, h_flex,
    h_resizable, resizable_panel, v_flex,
};
use gpui_kit::*;

use crate::ui::app_state::AppState;
use crate::application::contracts::{Command, NodeId};
use crate::application::private_hsms::{InputContextEvt, InputContextHsm, InputEffect};
use crate::ui::files_ops::FilesOps;
use crate::ui::input_router::{RoutedUiAction, UiAction};

use super::action_bar::{ActionBar, ActionBarEvent};
use super::file_watcher::{EVENT_DEBOUNCE, FALLBACK_POLL_INTERVAL, FileWatcher};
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

fn spawn_model_process(path: &Path) -> Result<(), String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("current executable unavailable: {error}"))?;
    std::process::Command::new(executable)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot start new process: {error}"))
}

/// Root window component: owns the title bar, action bar, fixed docks, and window space.
pub struct RootView {
    app: Entity<AppState>,
    action_bar: Entity<ActionBar>,
    outline: Entity<OutlinePane>,
    window_space: Entity<WindowSpace>,
    inspector: Entity<InspectorPane>,
    status_bar: Entity<StatusBar>,
    rename_input: Entity<InputState>,
    rename_target: Option<NodeId>,
    input_context: InputContextHsm,
    file_watcher: FileWatcher,
    focus_handle: FocusHandle,
    _app_sub: Subscription,
    _outline_sub: Subscription,
    _action_bar_sub: Subscription,
    _window_space_sub: Subscription,
    _rename_sub: Subscription,
}

impl RootView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let app = cx.new(|_| AppState::new());
        let file_watcher = FileWatcher::new();
        let watcher_events = file_watcher.events();
        let action_bar = cx.new(|cx| ActionBar::new(window, cx));
        let outline = cx.new(|cx| OutlinePane::new(app.clone(), cx));
        let window_space = cx.new(|cx| WindowSpace::new(app.clone(), window, cx));
        let inspector = cx.new(|cx| InspectorPane::new(app.clone(), cx));
        let status_bar = cx.new(|cx| StatusBar::new(app.clone(), cx));
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        let app_sub = cx.observe(&app, |this, app, cx| {
            let path = app.read(cx).display_projection().path;
            this.file_watcher.set_path(path.as_deref());
            let shell = app.read(cx).shell_projection();
            this.action_bar.update(cx, |bar, cx| {
                bar.set_history_state(shell.can_undo, shell.can_redo, cx);
                bar.set_move_state(shell.can_move_up, shell.can_move_down, cx);
                bar.set_codegen_state(shell.can_generate, shell.codegen_language, cx);
            });
            cx.notify();
        });
        let outline_sub = cx.subscribe_in(
            &outline,
            window,
            |this, _, event: &OutlineEvent, window, cx| {
                let OutlineEvent::Rename { node } = event;
                let node = *node;
                let current = this.app.read(cx).path_text_for_node(node);
                this.rename_input.update(cx, |state, cx| {
                    state.set_value(current, window, cx);
                });
                let focus = this.rename_input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                this.rename_target = Some(node);
                let _ = this.input_context.dispatch(&InputContextEvt::MODAL_OPEN_SIG);
                cx.notify();
            },
        );
        let action_bar_sub = cx.subscribe_in(
            &action_bar,
            window,
            |this, _, event: &ActionBarEvent, _window, cx| match event {
                ActionBarEvent::Undo => this.dispatch(Command::Undo, cx),
                ActionBarEvent::Redo => this.dispatch(Command::Redo, cx),
                ActionBarEvent::Generate => {
                    let pending = this
                        .inspector
                        .update(cx, |pane, cx| pane.pending_edits(cx));
                    this.dispatch(Command::GenerateCode { pending }, cx);
                }
                ActionBarEvent::LanguageChanged(language) => {
                    this.dispatch(Command::SetCodegenLanguage(*language), cx);
                }
                ActionBarEvent::MoveUp | ActionBarEvent::MoveDown => {
                    let delta = match event {
                        ActionBarEvent::MoveUp => -1,
                        ActionBarEvent::MoveDown => 1,
                        _ => return,
                    };
                    let selected = {
                        let app = this.app.read(cx);
                        app.edit_projection()
                            .selected
                            .or(app.display_projection().selection.selected)
                    };
                    let Some(node) = selected else {
                        return;
                    };
                    this.dispatch(Command::MoveNode { node, delta }, cx);
                }
            },
        );
        let window_space_sub = cx.subscribe_in(
            &window_space,
            window,
            |this, _, event: &WindowSpaceEvent, _window, cx| {
                let WindowSpaceEvent::FocusInspectorField { node, field } = event;
                this.inspector
                    .update(cx, |pane, cx| pane.request_focus(*node, field.clone(), cx));
            },
        );
        let rename_sub = cx.subscribe_in(
            &rename_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.commit_rename(cx);
                }
            },
        );
        let event_app = app.clone();
        cx.spawn(async move |_this, cx| {
            loop {
                if watcher_events.recv().await.is_err() {
                    break;
                }
                cx.background_executor().timer(EVENT_DEBOUNCE).await;
                while watcher_events.try_recv().is_ok() {}
                let _ = event_app.update(cx, |app, cx| app.dispatch(Command::PollExternal, cx));
            }
        })
        .detach();

        let fallback_app = app.clone();
        cx.spawn(async move |_this, cx| {
            loop {
                cx.background_executor()
                    .timer(FALLBACK_POLL_INTERVAL)
                    .await;
                let _ =
                    fallback_app.update(cx, |app, cx| app.dispatch(Command::PollExternal, cx));
            }
        })
        .detach();

        Self {
            app,
            action_bar,
            outline,
            window_space,
            inspector,
            status_bar,
            rename_input,
            rename_target: None,
            input_context: InputContextHsm::new(),
            file_watcher,
            focus_handle,
            _app_sub: app_sub,
            _outline_sub: outline_sub,
            _action_bar_sub: action_bar_sub,
            _window_space_sub: window_space_sub,
            _rename_sub: rename_sub,
        }
    }

    fn dispatch(&mut self, command: Command, cx: &mut Context<Self>) {
        let _ = self
            .app
            .update(cx, |app, cx| app.dispatch(command, cx));
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(node) = self.rename_target.take() else {
            return;
        };
        let new_path = self.rename_input.read(cx).value().to_string();
        let _ = self.input_context.dispatch(&InputContextEvt::DISMISS_SIG);
        self.dispatch(Command::RenamePath { node, new_path }, cx);
        cx.notify();
    }

    fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_target = None;
        let _ = self.input_context.dispatch(&InputContextEvt::DISMISS_SIG);
        cx.notify();
    }

    pub(crate) fn dispatch_ui_action(&mut self, action: UiAction, cx: &mut Context<Self>) {
        let event = match action {
            UiAction::Save => InputContextEvt::SAVE_SIG,
            UiAction::ClearFocus => InputContextEvt::ESCAPE_SIG,
            UiAction::Undo => InputContextEvt::UNDO_SIG,
            UiAction::Redo => InputContextEvt::REDO_SIG,
        };
        for effect in self.input_context.dispatch(&event) {
            match effect {
                InputEffect::Save => {
                    let pending = self
                        .inspector
                        .update(cx, |pane, cx| pane.pending_edits(cx));
                    self.dispatch(Command::Save { pending }, cx);
                }
                InputEffect::Undo => self.dispatch(Command::Undo, cx),
                InputEffect::Redo => self.dispatch(Command::Redo, cx),
                InputEffect::ClearSelection => self.dispatch(Command::ClearSelection, cx),
                InputEffect::CloseOverlay => {
                    if self.rename_target.is_some() {
                        self.rename_target = None;
                    }
                    cx.notify();
                }
            }
        }
    }

    pub fn open_startup_model(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.dispatch(Command::OpenModel(path), cx);
    }

    fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::open_model(cx);
        let app = self.app.clone();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let has_document =
                    app.read_with(cx, |app, _| app.shell_projection().has_document);
                if has_document {
                    if let Err(error) = spawn_model_process(&path) {
                        let _ = app.update(cx, |app, cx| {
                            app.dispatch(
                                Command::SetError(format!("Open error: {error}")),
                                cx,
                            )
                        });
                    }
                } else {
                    let _ =
                        app.update(cx, |app, cx| app.dispatch(Command::OpenModel(path), cx));
                }
            }
            Ok(None) => {}
            Err(error) => {
                let _ = app.update(cx, |app, cx| {
                    app.dispatch(Command::SetError(format!("Open error: {error}")), cx)
                });
            }
        })
        .detach();
    }

    fn prompt_save_as(&mut self, cx: &mut Context<Self>) {
        let (format, directory, suggested_name) = {
            let display = self.app.read(cx).display_projection();
            if !display.has_document {
                return;
            }
            let Some(format) = display.format else {
                return;
            };
            let directory = display
                .path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            let suggested_name = display
                .path
                .as_deref()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("new_model.{}", format.label()));
            (format, directory, suggested_name)
        };
        let pending = self
            .inspector
            .update(cx, |pane, cx| pane.pending_edits(cx));

        let result = FilesOps::save_model_as(cx, directory, suggested_name, format);
        let app = self.app.clone();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let _ = app.update(cx, |app, cx| {
                    app.dispatch(Command::SaveAs { path, pending }, cx)
                });
            }
            Ok(None) => {}
            Err(error) => {
                let _ = app.update(cx, |app, cx| {
                    app.dispatch(Command::SetError(format!("Save As error: {error}")), cx)
                });
            }
        })
        .detach();
    }

    fn prompt_new(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::new_model(cx);
        let app = self.app.clone();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let _ = app.update(cx, |app, cx| app.dispatch(Command::NewModel(path), cx));
            }
            Ok(None) => {}
            Err(error) => {
                let _ = app.update(cx, |app, cx| {
                    app.dispatch(Command::SetError(format!("New error: {error}")), cx)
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
        let has_document = self.app.read(cx).shell_projection().has_document;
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
        let save_as = Button::new("titlebar-save-as")
            .icon(AssetIconName::Save)
            .tooltip("Save As")
            .accessibility_label("Save As")
            .ghost()
            .with_size(Size::Small)
            .disabled(!has_document)
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.prompt_save_as(cx)));

        let mut root =
            v_flex()
                .relative()
                .size_full()
                .bg(theme.background)
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .rounded_bl(radii.bottom_left)
                .rounded_br(radii.bottom_right)
                .text_color(theme.foreground)
                .track_focus(&self.focus_handle)
                .key_context("RootView")
                .on_action(cx.listener(|this, action: &RoutedUiAction, _window, cx| {
                    this.dispatch_ui_action(action.action, cx)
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
                                    .w(px(92.0))
                                    .occlude()
                                    .items_center()
                                    .gap_1()
                                    .child(open)
                                    .child(new)
                                    .child(save_as),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .h_full()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .pl(px(118.0))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(
                                        Icon::default()
                                            .data(include_bytes!(
                                                "../../assets/icons/sm_hub.svg"
                                            ))
                                            .with_size(px(20.0))
                                            .text_color(theme.foreground),
                                    )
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
                                .child(resizable_panel().size(px(200.0)).fixed().child(
                                    div().size_full().p(px(8.0)).child(self.outline.clone()),
                                ))
                                .child(resizable_panel().child(self.window_space.clone()))
                                .child(resizable_panel().size(px(260.0)).fixed().child(
                                    div().size_full().p(px(8.0)).child(self.inspector.clone()),
                                )),
                        ),
                )
                .child(self.status_bar.clone());

        let rename_open = self.rename_target.is_some();
        if rename_open {
            let rename_input = self.rename_input.clone();
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(gpui_kit::Rgba {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.35,
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        v_flex()
                            .w(px(380.0))
                            .gap_2()
                            .p_3()
                            .rounded(theme.radius_lg)
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Rename file or directory"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Trailing / means directory; remove or add it to switch between directory and file. Enter confirms."),
                            )
                            .child(Input::new(&rename_input).w_full())
                            .child(
                                h_flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        Button::new("rename-cancel")
                                            .child("Cancel")
                                            .ghost()
                                            .with_size(Size::Small)
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.cancel_rename(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("rename-confirm")
                                            .child("Rename")
                                            .primary()
                                            .with_size(Size::Small)
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.commit_rename(cx);
                                            })),
                                    ),
                            ),
                    ),
            );
        }
        root
    }
}
