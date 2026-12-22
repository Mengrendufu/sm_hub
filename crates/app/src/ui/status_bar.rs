use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::*;

use crate::application::document_session::DocumentSession;

/// Bottom status strip: document path, format/dirty state, file status and errors.
pub struct StatusBar {
    session: Entity<DocumentSession>,
    _observe: Subscription,
}

impl StatusBar {
    pub fn new(session: Entity<DocumentSession>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&session, |_, _, cx| cx.notify());
        Self {
            session,
            _observe: observe,
        }
    }
}

impl Render for StatusBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let session = self.session.read(cx);
        let mut bar = h_flex()
            .id("status-bar")
            .flex_none()
            .w_full()
            .h(px(24.0))
            .px_2()
            .items_center()
            .gap_2()
            .bg(theme.background)
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .text_color(theme.muted_foreground);

        if let Some(path) = session.path() {
            let path = path.display().to_string();
            let format = session
                .format()
                .map(|format| format.label().to_string())
                .unwrap_or_default();
            let state = if session.dirty() { "Modified" } else { "Saved" };
            bar = bar
                .child(div().max_w(px(420.0)).truncate().child(path))
                .child(div().flex_none().child(format!("{format} · {state}")))
                .child(
                    div()
                        .flex_none()
                        .child(format!("File: {}", session.file_status().label())),
                )
                .child(
                    div()
                        .flex_none()
                        .child(format!("Diagnostics: {}", session.diagnostics().len())),
                );
            if let Some(error) = session.error() {
                bar = bar.child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_color(theme.danger)
                        .child(error.to_string()),
                );
            }
        } else {
            bar = bar.child(div().child("No model open"));
        }

        bar.child(div().flex_1())
            .child(div().flex_none().child("sm_hub"))
    }
}
