use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, Size, TitleBar, h_flex, v_flex,
};
use gpui_kit::*;

use crate::application::files_ops::FilesOps;
use crate::application::input_router::InputRouter;

use super::action_bar::ActionBar;
use super::empty_view::EmptyView;

/// Root window component: owns the title bar and display-element composition.
pub struct RootView {
    action_bar: Entity<ActionBar>,
    content: Entity<EmptyView>,
    focus_handle: FocusHandle,
}

impl RootView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let action_bar = cx.new(|cx| ActionBar::new(window, cx));
        let content = cx.new(|_| EmptyView::new());
        Self {
            action_bar,
            content,
            focus_handle,
        }
    }

    fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::open_model(cx);
        let content = self.content.clone();
        cx.spawn(async move |_this, cx| {
            let hint = match result.await {
                Ok(Some(path)) => format!("selected: {}", path.display()),
                Ok(None) => return,
                Err(err) => err.to_string(),
            };
            let _ = content.update(cx, |view, cx| {
                view.set_hint(Some(hint.into()), cx);
            });
        })
        .detach();
    }

    fn prompt_new(&mut self, cx: &mut Context<Self>) {
        let result = FilesOps::new_model(cx);
        let content = self.content.clone();
        cx.spawn(async move |_this, cx| {
            let hint = match result.await {
                Ok(Some(path)) => format!("new: {}", path.display()),
                Ok(None) => return,
                Err(err) => err.to_string(),
            };
            let _ = content.update(cx, |view, cx| {
                view.set_hint(Some(hint.into()), cx);
            });
        })
        .detach();
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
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
            .text_color(theme.foreground)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if InputRouter::resolve_key(event).is_some() {
                    // Undo/Redo execution stays disabled until an undo history exists;
                    // resolve_key already rejects held (auto-repeat) key events so each
                    // non-repeat keydown resolves at most one action.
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
            .child(v_flex().flex_1().min_h(px(0.0)).child(self.content.clone()))
    }
}
