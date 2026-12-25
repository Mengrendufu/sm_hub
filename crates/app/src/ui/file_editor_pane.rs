use std::collections::HashSet;

use gpui_kit::component::input::{Editor, EditorState, InputEvent, TabSize};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, v_flex};
use gpui_kit::*;

use crate::application::contracts::{Command, RenderProjection, WindowId};
use crate::application::model_editing::ModelEditKind;
use crate::ui::app_state::AppState;
use crate::ui::editor_sync::sync_editor_text;

fn language_for_path(path: &str) -> Option<&'static str> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("c") | Some("h") => Some("c"),
        Some("rs") => Some("rust"),
        _ => None,
    }
}

/// Floating editor for one QModel `<file>` template. It owns only local text
/// input state; the model remains authoritative in the backend and edits are
/// committed through `ModelEditKind::FileText` commands.
pub struct FileEditorPane {
    app: Entity<AppState>,
    window_id: WindowId,
    editor: Entity<EditorState>,
    last_edit_revision: u64,
    _observe: Subscription,
    _editor_sub: Subscription,
}

impl FileEditorPane {
    pub fn new(
        app: Entity<AppState>,
        window_id: WindowId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .soft_wrap(false)
                .tab_size(TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                })
        });
        let editor_sub = cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let value = editor.read(cx).value().to_string();
            let node = match this
                .app
                .read(cx)
                .render_projection(this.window_id, &HashSet::new())
            {
                RenderProjection::File { node, .. } => node,
                _ => return,
            };
            this.app.update(cx, |app, cx| {
                let _ = app.dispatch(
                    Command::CommitField {
                        node,
                        target: ModelEditKind::FileText,
                        value,
                    },
                    cx,
                );
            });
            this.last_edit_revision = this.app.read(cx).edit_projection().revision;
            cx.notify();
        });
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            window_id,
            editor,
            last_edit_revision: u64::MAX,
            _observe: observe,
            _editor_sub: editor_sub,
        }
    }
}

impl Render for FileEditorPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let edit_revision = self.app.read(cx).edit_projection().revision;
        let projection = self.app.read(cx).render_projection(self.window_id, &HashSet::new());
        let path = match projection {
            RenderProjection::File { path, text, .. } => {
                if edit_revision != self.last_edit_revision {
                    let language = language_for_path(&path).unwrap_or("text");
                    self.editor.update(cx, |state, cx| {
                        sync_editor_text(state, &text, window, cx);
                        state.set_highlighter(language, cx);
                    });
                    self.last_edit_revision = edit_revision;
                }
                Some(path)
            }
            _ => None,
        };
        let theme = cx.theme();
        match path {
            Some(path) => v_flex()
                .size_full()
                .gap_1()
                .p_2()
                .bg(theme.background)
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(path),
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
                ),
            None => v_flex()
                .size_full()
                .p_3()
                .bg(theme.background)
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("file unavailable"),
                ),
        }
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
