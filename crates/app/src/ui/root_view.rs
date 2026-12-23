use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as AssetIconName;
use gpui_kit::base::{ResizeHandleContext, ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, Size, TitleBar, h_flex,
    h_resizable, resizable_panel, v_flex,
};
use gpui_kit::*;

use crate::application::document_session::{DocumentSession, OutlineKind, RenderSnapshot};
use crate::application::files_ops::FilesOps;
use crate::application::input_router::{RoutedUiAction, UiAction};
use crate::application::model_core::ModelFormat;
use crate::application::window_manager::{WindowContent, WindowManager};

use super::action_bar::{ActionBar, ActionBarEvent};
use super::inspector_pane::InspectorPane;
use super::outline_pane::{OutlineEvent, OutlinePane};
use super::status_bar::StatusBar;
use super::window_space::{WindowSpace, WindowSpaceEvent};
use super::{Selection, SelectionState};

fn snapshot_selected_key(snapshot: Option<&RenderSnapshot>) -> Option<String> {
    match snapshot {
        Some(RenderSnapshot::Statechart { selected_key, .. })
        | Some(RenderSnapshot::UModelLayout { selected_key, .. }) => Some(selected_key.clone()),
        _ => None,
    }
}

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

/// Root window component: owns the title bar, action bar, fixed docks, document session, and window space.
pub struct RootView {
    action_bar: Entity<ActionBar>,
    session: Entity<DocumentSession>,
    window_manager: Entity<WindowManager>,
    selection: Entity<SelectionState>,
    outline: Entity<OutlinePane>,
    window_space: Entity<WindowSpace>,
    inspector: Entity<InspectorPane>,
    status_bar: Entity<StatusBar>,
    has_document: bool,
    rename_input: Entity<InputState>,
    rename_target: Option<String>,
    focus_handle: FocusHandle,
    _session_sub: Subscription,
    _outline_sub: Subscription,
    _window_space_sub: Subscription,
    _action_bar_sub: Subscription,
    _rename_sub: Subscription,
}

impl RootView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let action_bar = cx.new(|cx| ActionBar::new(window, cx));
        let session = cx.new(|_| DocumentSession::new());
        let window_manager = cx.new(|cx| WindowManager::new(cx));
        let selection = cx.new(|_| SelectionState::new());
        let outline = cx.new(|cx| OutlinePane::new(session.clone(), selection.clone(), cx));
        let window_space = cx.new(|cx| {
            WindowSpace::new(
                window_manager.clone(),
                session.clone(),
                selection.clone(),
                window,
                cx,
            )
        });
        let inspector = cx.new(|cx| InspectorPane::new(session.clone(), selection.clone(), cx));
        let status_bar = cx.new(|cx| StatusBar::new(session.clone(), cx));
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        let session_sub = cx.observe_in(&session, window, |this, session, window, cx| {
            let (can_undo, can_redo, has_document) = {
                let session = session.read(cx);
                (
                    session.can_undo(),
                    session.can_redo(),
                    session.has_document(),
                )
            };
            let document_presence_changed = this.has_document != has_document;
            this.has_document = has_document;
            this.action_bar
                .update(cx, |bar, cx| bar.set_history_state(can_undo, can_redo, cx));
            let remap = session.read(cx).selection_remap().cloned();
            if let Some(remap) = remap {
                let render_windows: Vec<(u64, String)> = this
                    .window_manager
                    .read(cx)
                    .windows()
                    .iter()
                    .map(|window| {
                        let WindowContent::Render { key, .. } = &window.content;
                        (window.id, key.clone())
                    })
                    .collect();
                for (id, old_key) in render_windows {
                    if let Some(new_key) = remap.remap_key(Some(&old_key))
                        && new_key != old_key
                    {
                        let title = session.read(cx).render_title(&new_key);
                        this.window_manager.update(cx, |manager, cx| {
                            manager.retarget_render_key(id, new_key, title, cx);
                        });
                    }
                }
                let selection = this.selection.read(cx);
                let current = Selection {
                    key: selection.key().map(str::to_string),
                    outline_key: selection.outline_key().map(str::to_string),
                    render_key: selection.render_key().map(str::to_string),
                };
                let next = Selection {
                    key: remap.remap_key(current.key.as_deref()),
                    outline_key: remap.remap_key(current.outline_key.as_deref()),
                    render_key: remap.remap_key(current.render_key.as_deref()),
                };
                if next != current {
                    this.set_selection(next, cx);
                }
            }
            let stale_selection = {
                let selected_key = this.selection.read(cx).key().map(str::to_string);
                match selected_key {
                    Some(key) => {
                        let session = session.read(cx);
                        session.selection_info(&key).is_none()
                            && session.outline_key_for_render_key(&key).is_none()
                    }
                    None => false,
                }
            };
            if stale_selection {
                this.clear_selection(cx);
                window.focus(&this.focus_handle, cx);
            }
            if document_presence_changed {
                cx.notify();
            }
        });
        let outline_sub = cx.subscribe_in(
            &outline,
            window,
            |this, _, event: &OutlineEvent, window, cx| match event {
                OutlineEvent::Open { key, kind } => {
                    let key = key.clone();
                    let kind = *kind;
                    let open_render = match this.session.read(cx).format() {
                        Some(ModelFormat::QModel) => kind == OutlineKind::Statechart,
                        _ => true,
                    };
                    let render_key = if open_render {
                        let snapshot = this.session.read(cx).render_snapshot(&key);
                        snapshot_selected_key(snapshot.as_ref())
                    } else {
                        this.selection.read(cx).render_key().map(str::to_string)
                    };
                    let render_key_value = render_key.clone();
                    this.set_selection(
                        Selection {
                            key: Some(key.clone()),
                            outline_key: Some(key.clone()),
                            render_key,
                        },
                        cx,
                    );
                    if !open_render {
                        return;
                    }
                    let title = this
                        .session
                        .read(cx)
                        .render_title(&key)
                        .unwrap_or_else(|| "model".to_string());
                    let window_key =
                        if matches!(this.session.read(cx).format(), Some(ModelFormat::QModel)) {
                            render_key_value.unwrap_or_else(|| key.clone())
                        } else {
                            key
                        };
                    let size_hint =
                        if matches!(this.session.read(cx).format(), Some(ModelFormat::UModel)) {
                            (520.0, 420.0)
                        } else {
                            (440.0, 320.0)
                        };
                    this.window_manager.update(cx, |manager, cx| {
                        manager.open_render(window_key, title, size_hint, cx);
                    });
                }
                OutlineEvent::Rename { key } => {
                    let key = key.clone();
                    let current = this
                        .session
                        .read(cx)
                        .path_text_for_key(&key)
                        .unwrap_or_default();
                    this.rename_input.update(cx, |state, cx| {
                        state.set_value(current, window, cx);
                    });
                    let focus = this.rename_input.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    this.rename_target = Some(key);
                    cx.notify();
                }
                OutlineEvent::ClearSelection => this.clear_selection(cx),
            },
        );
        let window_space_sub = cx.subscribe_in(
            &window_space,
            window,
            |this, _, event: &WindowSpaceEvent, _window, cx| match event {
                WindowSpaceEvent::SelectRender { key } => {
                    let key = key.clone();
                    let outline_key = this.session.read(cx).outline_key_for_render_key(&key);
                    this.set_selection(
                        Selection {
                            key: Some(key.clone()),
                            outline_key,
                            render_key: Some(key),
                        },
                        cx,
                    );
                }
                WindowSpaceEvent::AddChoiceBranch { key, else_branch } => {
                    let key = key.clone();
                    let else_branch = *else_branch;
                    let session = this.session.clone();
                    let _ = session.update(cx, |session, cx| {
                        let guard = if else_branch { None } else { Some("") };
                        session.add_branch(&key, guard, cx)
                    });
                }
            },
        );
        let action_bar_sub = cx.subscribe_in(
            &action_bar,
            window,
            |this, _, event: &ActionBarEvent, window, cx| match event {
                ActionBarEvent::Undo => this.perform_history(true, window, cx),
                ActionBarEvent::Redo => this.perform_history(false, window, cx),
                ActionBarEvent::MoveUp | ActionBarEvent::MoveDown => {
                    let delta = match event {
                        ActionBarEvent::MoveUp => -1,
                        ActionBarEvent::MoveDown => 1,
                        _ => return,
                    };
                    let key = this.selection.read(cx).key().map(str::to_string);
                    let Some(key) = key else {
                        return;
                    };
                    let session = this.session.clone();
                    let _ =
                        session.update(cx, |session, cx| session.move_selection(&key, delta, cx));
                    this.update_move_state(cx);
                }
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
            selection,
            outline,
            window_space,
            inspector,
            status_bar,
            has_document: false,
            rename_input,
            rename_target: None,
            focus_handle,
            _session_sub: session_sub,
            _outline_sub: outline_sub,
            _window_space_sub: window_space_sub,
            _action_bar_sub: action_bar_sub,
            _rename_sub: rename_sub,
        }
    }

    fn perform_history(&mut self, undo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let changed = session.update(cx, |session, cx| {
            if undo {
                session.undo(cx)
            } else {
                session.redo(cx)
            }
        });
        if !changed {
            return;
        }
        // Keep the current selection when it still exists after restoring the
        // history snapshot so the focused Inspector editor stays usable for
        // subsequent redo/undo; clear it when the restored snapshot dropped it.
        let selected_key = self.selection.read(cx).key().map(str::to_string);
        let still_exists = selected_key.as_deref().is_some_and(|key| {
            let session = self.session.read(cx);
            session.selection_info(key).is_some()
                || session.outline_key_for_render_key(key).is_some()
        });
        if !still_exists {
            self.clear_selection(cx);
            window.focus(&self.focus_handle, cx);
        }
        self.update_move_state(cx);
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.rename_target.take() else {
            return;
        };
        let value = self.rename_input.read(cx).value().to_string();
        let session = self.session.clone();
        let result = session.update(cx, |session, cx| session.rename_file_path(&key, &value, cx));
        if result.is_ok() {
            self.clear_selection(cx);
        }
        cx.notify();
    }

    fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_target = None;
        cx.notify();
    }

    fn clear_focus(&mut self, cx: &mut Context<Self>) {
        self.clear_selection(cx);
    }

    fn set_selection(&mut self, selection: Selection, cx: &mut Context<Self>) {
        self.selection
            .update(cx, |state, cx| state.set(selection, cx));
        self.update_move_state(cx);
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selection.update(cx, |state, cx| state.clear(cx));
        self.update_move_state(cx);
    }

    fn update_move_state(&mut self, cx: &mut Context<Self>) {
        let key = self.selection.read(cx).key().map(str::to_string);
        let (up, down) = key
            .as_deref()
            .map(|key| self.session.read(cx).can_move_selection(key))
            .unwrap_or((false, false));
        self.action_bar.update(cx, |bar, cx| {
            bar.set_move_state(up, down, cx);
        });
    }

    fn dispatch_ui_action(
        &mut self,
        action: UiAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            UiAction::Save => {
                // A focused Inspector input may still own an uncommitted
                // value; apply it before saving so Ctrl-S never writes stale
                // working text.
                let committed = self
                    .inspector
                    .update(cx, |pane, cx| pane.commit_pending(cx));
                match committed {
                    Ok(()) => {
                        let _ = self.session.update(cx, |session, cx| session.save(cx));
                    }
                    Err(error) => {
                        let _ = self
                            .session
                            .update(cx, |session, cx| session.set_error(error, cx));
                    }
                }
            }
            UiAction::ClearFocus => self.clear_focus(cx),
            UiAction::Undo => self.perform_history(true, window, cx),
            UiAction::Redo => self.perform_history(false, window, cx),
        }
    }

    pub fn open_startup_model(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let _ = self.open_in_current_process(path, cx);
    }

    fn open_in_current_process(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let opened = self
            .session
            .update(cx, |session, cx| session.open(path, cx));
        if opened.is_err() {
            return opened;
        }

        self.clear_selection(cx);

        let (initial, size_hint) = {
            let session = self.session.read(cx);
            let initial = session.initial_render_key().map(|key| {
                let title = session
                    .render_title(&key)
                    .unwrap_or_else(|| "model".to_string());
                let snapshot = session.render_snapshot(&key);
                let selected_key = snapshot_selected_key(snapshot.as_ref());
                (key, title, selected_key)
            });
            let size_hint = if matches!(session.format(), Some(ModelFormat::UModel)) {
                (520.0, 420.0)
            } else {
                (440.0, 320.0)
            };
            (initial, size_hint)
        };

        let _ = self
            .window_manager
            .update(cx, |manager, cx| manager.clear_windows(cx));
        let initial_render_key = initial
            .as_ref()
            .and_then(|(_, _, selected_key)| selected_key.clone());
        if let Some((key, title, _)) = initial {
            let _ = self.window_manager.update(cx, |manager, cx| {
                manager.open_render(key, title, size_hint, cx);
            });
        }
        self.set_selection(
            Selection {
                key: None,
                outline_key: None,
                render_key: initial_render_key,
            },
            cx,
        );
        Ok(())
    }

    fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::open_model(cx);
        let session = self.session.clone();
        cx.spawn(async move |this, cx| match result.await {
            Ok(Some(path)) => {
                let has_document = session.read_with(cx, |session, _| session.has_document());
                if has_document {
                    if let Err(error) = spawn_model_process(&path) {
                        let _ = session.update(cx, |session, cx| {
                            session.set_error(format!("Open error: {error}"), cx)
                        });
                    }
                } else {
                    let _ = this.update(cx, |root, cx| {
                        let _ = root.open_in_current_process(path, cx);
                    });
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

    fn prompt_save_as(&mut self, cx: &mut Context<Self>) {
        if !self.session.read(cx).has_document() {
            return;
        }
        if let Err(error) = self
            .inspector
            .update(cx, |pane, cx| pane.commit_pending(cx))
        {
            let _ = self
                .session
                .update(cx, |session, cx| session.set_error(error, cx));
            return;
        }

        let (format, directory, suggested_name) = {
            let session = self.session.read(cx);
            let Some(format) = session.format() else {
                return;
            };
            let path = session.path();
            let directory = path.and_then(Path::parent).map(Path::to_path_buf);
            let suggested_name = path
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("new_model.{}", format.label()));
            (format, directory, suggested_name)
        };

        let result = FilesOps::save_model_as(cx, directory, suggested_name, format);
        let session = self.session.clone();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let _ = session.update(cx, |session, cx| {
                    let _ = session.save_as(path, cx);
                });
            }
            Ok(None) => {}
            Err(error) => {
                let _ = session.update(cx, |session, cx| {
                    session.set_error(format!("Save As error: {error}"), cx)
                });
            }
        })
        .detach();
    }

    fn prompt_new(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::new_model(cx);
        let session = self.session.clone();
        let manager = self.window_manager.clone();
        let root = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| match result.await {
            Ok(Some(path)) => {
                let initial = session.update(cx, |session, cx| {
                    session.new_at(path, cx);
                    session.initial_render_key().map(|key| {
                        let title = session
                            .render_title(&key)
                            .unwrap_or_else(|| "model".to_string());
                        let snapshot = session.render_snapshot(&key);
                        let selected_key = snapshot_selected_key(snapshot.as_ref());
                        (key, title, selected_key)
                    })
                });
                let _ = manager.update(cx, |manager, cx| manager.clear_windows(cx));
                let initial_render_key = initial
                    .as_ref()
                    .and_then(|(_, _, selected_key)| selected_key.clone());
                if let Some((key, title, _)) = initial {
                    let _ = manager.update(cx, |manager, cx| {
                        manager.open_render(key, title, (520.0, 420.0), cx);
                    });
                }
                let _ = root.update(cx, |root, cx| {
                    root.clear_selection(cx);
                    root.set_selection(
                        Selection {
                            key: None,
                            outline_key: None,
                            render_key: initial_render_key,
                        },
                        cx,
                    );
                });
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
        let save_as = Button::new("titlebar-save-as")
            .icon(AssetIconName::Save)
            .tooltip("Save As")
            .accessibility_label("Save As")
            .ghost()
            .with_size(Size::Small)
            .disabled(!self.has_document)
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
                .on_action(cx.listener(|this, action: &RoutedUiAction, window, cx| {
                    this.dispatch_ui_action(action.action, window, cx)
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
                                    .pl(px(118.0))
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
