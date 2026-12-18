use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub struct StatusBar {
    status: String,
    error: Option<String>,
}

impl StatusBar {
    pub fn new() -> Self {
        Self {
            status: "ready".to_string(),
            error: None,
        }
    }

    pub fn set(&mut self, status: String, error: Option<String>) {
        self.status = status;
        self.error = error;
    }
}

impl Render for StatusBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .bg(cx.theme().background)
            .items_center()
            .border_t_1()
            .border_color(cx.theme().border)
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(div().child(self.status.clone()))
            .when_some(self.error.clone(), |this, err| {
                this.child(div().text_color(cx.theme().danger).child(err))
            })
            .child(div().flex_1())
            .child(div().child("sm_hub"))
    }
}
