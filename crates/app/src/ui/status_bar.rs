use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::*;

use crate::application::model_core::DiagnosticSeverity;
use crate::ui::app_state::AppState;

/// Bottom status strip: document path, format/dirty state, file status and errors.
pub struct StatusBar {
    app: Entity<AppState>,
    _observe: Subscription,
}

impl StatusBar {
    pub fn new(app: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            _observe: observe,
        }
    }
}

impl Render for StatusBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let projection = self.app.read(cx).display_projection();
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

        if let Some(path) = projection.path.as_ref() {
            let path = path.display().to_string();
            let format = projection
                .format
                .map(|format| format.label().to_string())
                .unwrap_or_default();
            let state = if projection.dirty {
                "Modified"
            } else {
                "Saved"
            };
            bar = bar
                .child(div().max_w(px(420.0)).truncate().child(path))
                .child(div().flex_none().child(format!("{format} · {state}")))
                .child(
                    div().flex_none().child(format!(
                        "File: {}",
                        projection.file_status.label()
                    )),
                );
            let first_error = projection
                .diagnostics
                .iter()
                .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
                .map(|diagnostic| format!("line {}: {}", diagnostic.line, diagnostic.message));
            if let Some(error) = projection.error {
                if first_error.as_deref() != Some(error.as_str()) {
                    bar = bar.child(
                        div()
                            .min_w(px(0.0))
                            .truncate()
                            .text_color(theme.danger)
                            .child(error),
                    );
                }
            }
        } else {
            bar = bar.child(div().child("No model open"));
        }

        if let Some(status) = projection.codegen_status {
            let color = if status.is_error {
                theme.danger
            } else {
                theme.muted_foreground
            };
            bar = bar.child(
                div()
                    .min_w(px(0.0))
                    .truncate()
                    .text_color(color)
                    .child(status.message),
            );
        }

        bar.child(div().flex_1())
            .child(div().flex_none().child("sm_hub"))
    }
}
