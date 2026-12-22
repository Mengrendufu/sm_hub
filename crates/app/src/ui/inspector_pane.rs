use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

use crate::application::document_session::{DocumentSession, InspectorInfo};

/// Right dock: properties of the selected model element.
pub struct InspectorPane {
    session: Entity<DocumentSession>,
    selected: Option<String>,
    _observe: Subscription,
}

impl InspectorPane {
    pub fn new(session: Entity<DocumentSession>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&session, |this, session, cx| {
            if let Some(key) = &this.selected {
                if session.read(cx).selection_info(key).is_none() {
                    this.selected = None;
                }
            }
            cx.notify();
        });
        Self {
            session,
            selected: None,
            _observe: observe,
        }
    }

    pub fn set_selected(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        if self.selected == key {
            return;
        }
        self.selected = key;
        cx.notify();
    }
}

fn render_info(info: &InspectorInfo, theme: &gpui_kit::component::Theme) -> Div {
    let mut content = v_flex().w_full().gap_2().child(
        div()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(theme.foreground)
            .child(info.title.clone()),
    );
    for (label, value) in &info.fields {
        let block = matches!(label.as_str(), "Code" | "Doc" | "Note") || value.contains('\n');
        let value_el = if block {
            div()
                .w_full()
                .p_1()
                .rounded(theme.radius)
                .bg(theme.muted)
                .font_family(theme.mono_font_family.clone())
                .text_xs()
                .text_color(theme.foreground)
                .child(value.clone())
        } else {
            div()
                .text_sm()
                .text_color(theme.foreground)
                .child(value.clone())
        };
        content = content.child(
            v_flex()
                .w_full()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label.clone()),
                )
                .child(value_el),
        );
    }
    content
}

impl Render for InspectorPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let has_document = self.session.read(cx).has_document();
        let info = self
            .selected
            .as_deref()
            .and_then(|key| self.session.read(cx).selection_info(key));

        let scroll = v_flex()
            .id("inspector-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_2();

        match info {
            Some(info) => v_flex()
                .size_full()
                .bg(theme.sidebar)
                .rounded(theme.radius_lg)
                .child(scroll.child(render_info(&info, &theme))),
            None => {
                let hint = if has_document {
                    "Select a node in the Outline."
                } else {
                    "No model open — use New… or Open…"
                };
                v_flex()
                    .size_full()
                    .bg(theme.sidebar)
                    .rounded(theme.radius_lg)
                    .child(
                        scroll.child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(hint),
                        ),
                    )
            }
        }
    }
}
