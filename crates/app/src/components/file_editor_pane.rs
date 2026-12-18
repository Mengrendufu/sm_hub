use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, v_flex};
use gpui_kit::*;

fn language_for_path(path: &str) -> Option<&'static str> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("c") | Some("h") => Some("c"),
        Some("rs") => Some("rust"),
        _ => None,
    }
}

pub struct FileEditorPane {
    path: Option<String>,
    editor: Entity<EditorState>,
}

impl FileEditorPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| EditorState::new(window, cx).soft_wrap(false));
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
        let lang = language_for_path(path);
        self.editor.update(cx, |state, cx| {
            state.set_value(content, window, cx);
            match lang {
                Some(lang) => state.set_highlighter(lang, cx),
                None => state.set_highlighter("text", cx),
            }
        });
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
                        Editor::new(&self.editor)
                            .w_full()
                            .h_full()
                            .with_size(Size::Small),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::language_for_path;

    #[test]
    fn language_follows_file_extension() {
        assert_eq!(language_for_path("src/main.c"), Some("c"));
        assert_eq!(language_for_path("include/main.h"), Some("c"));
        assert_eq!(language_for_path("src/lib.rs"), Some("rust"));
        assert_eq!(language_for_path("Makefile"), None);
        assert_eq!(language_for_path("notes.txt"), None);
    }
}
