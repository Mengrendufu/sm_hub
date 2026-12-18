use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, v_flex};
use gpui_kit::*;

pub struct FileEditorPane {
    path: Option<String>,
    editor: Entity<TextareaState>,
}

impl FileEditorPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| TextareaState::new(window, cx).rows(8));
        Self {
            path: None,
            editor,
        }
    }

    pub fn set_file(
        &mut self,
        path: &str,
        content: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.path = Some(path.to_string());
        self.editor
            .update(cx, |state, cx| state.set_value(content, window, cx));
        cx.notify();
    }
}

impl Render for FileEditorPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .gap_1()
            .p_2()
            .bg(cx.theme().background)
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.path.clone().unwrap_or_else(|| "(no file)".to_string())),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(
                        Textarea::new(&self.editor)
                            .w_full()
                            .h_full()
                            .with_size(Size::Small),
                    ),
            )
    }
}
