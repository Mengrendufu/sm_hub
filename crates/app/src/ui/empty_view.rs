use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

/// Empty content component: the only display element in the current UI baseline.
pub struct EmptyView {
    hint: Option<SharedString>,
}

impl EmptyView {
    pub fn new() -> Self {
        Self { hint: None }
    }

    pub fn set_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        self.hint = hint;
        cx.notify();
    }
}

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mut root = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .text_color(theme.foreground)
            .child("smodel");
        if let Some(hint) = &self.hint {
            root = root.child(
                div()
                    .pt_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(hint.clone()),
            );
        }
        root
    }
}
