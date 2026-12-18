use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IndexPath, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolbarEvent {
    NewModel,
    OpenModel,
    Save,
    SaveAs,
    CloseDocument,
    Undo,
    Redo,
    Generate,
    LanguageChanged(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolbarProps {
    pub has_document: bool,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub is_umodel: bool,
}

pub struct Toolbar {
    props: ToolbarProps,
    lang_select: Entity<SelectState<SearchableVec<String>>>,
    _lang_sub: Subscription,
}

impl EventEmitter<ToolbarEvent> for Toolbar {}

impl Toolbar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let languages = vec!["C".to_string(), "Rust".to_string()];
        let lang_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(languages),
                Some(IndexPath::new(1)),
                window,
                cx,
            )
        });
        let _lang_sub = cx.subscribe(
            &lang_select,
            |_this, _, event: &SelectEvent<SearchableVec<String>>, cx| {
                if let SelectEvent::Confirm(Some(lang)) = event {
                    cx.emit(ToolbarEvent::LanguageChanged(lang.clone()));
                    cx.notify();
                }
            },
        );
        Self {
            props: ToolbarProps {
                has_document: false,
                dirty: false,
                can_undo: false,
                can_redo: false,
                is_umodel: false,
            },
            lang_select,
            _lang_sub,
        }
    }

    pub fn set_props(&mut self, props: ToolbarProps) {
        self.props = props;
    }

    /// Reflect the active model's remembered language in the Select.
    pub fn set_language(&mut self, lang: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.lang_select.read(cx).selected_value().map(|v| v.as_str()) == Some(lang) {
            return;
        }
        let value = lang.to_string();
        self.lang_select
            .update(cx, |select, cx| select.set_selected_value(&value, window, cx));
        cx.notify();
    }
}

impl Render for Toolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_doc = self.props.has_document;
        let can_undo = self.props.can_undo;
        let can_redo = self.props.can_redo;
        let dirty = self.props.dirty;
        let is_umodel = self.props.is_umodel;
        let size = Size::Small;

        v_flex()
            .w_full()
            .gap(px(2.0))
            .px_1()
            .py_1()
            .bg(cx.theme().background)
            .border_b_1()
            .border_color(cx.theme().border)
            .text_sm()
            // Row 1: file operations.
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("tb-new")
                            .label("New…")
                            .with_size(size)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::NewModel);
                            })),
                    )
                    .child(
                        Button::new("tb-open")
                            .label("Open…")
                            .with_size(size)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::OpenModel);
                            })),
                    )
                    .child(
                        Button::new("tb-save")
                            .label("Save")
                            .with_size(size)
                            .disabled(!has_doc)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::Save);
                            })),
                    )
                    .child(
                        Button::new("tb-save-as")
                            .label("Save As…")
                            .with_size(size)
                            .disabled(!has_doc || is_umodel)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::SaveAs);
                            })),
                    )
                    .child(
                        Button::new("tb-close")
                            .label("Close")
                            .with_size(size)
                            .disabled(!has_doc)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::CloseDocument);
                            })),
                    )
                    .child(div().flex_1())
                    .when(has_doc && dirty, |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child("● unsaved"),
                        )
                    }),
            )
            // Row 2: undo / redo / language / generate.
            .child(
                h_flex()
                    .w_full()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("tb-undo")
                            .label("Undo")
                            .ghost()
                            .with_size(size)
                            .disabled(!can_undo)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::Undo);
                            })),
                    )
                    .child(
                        Button::new("tb-redo")
                            .label("Redo")
                            .ghost()
                            .with_size(size)
                            .disabled(!can_redo)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::Redo);
                            })),
                    )
                    .child(
                        Button::new("tb-generate")
                            .label("Generate")
                            .primary()
                            .with_size(size)
                            .disabled(!has_doc || is_umodel)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(ToolbarEvent::Generate);
                            })),
                    )
                    .child(
                        div().w(px(116.0)).flex_none().child(
                            Select::new(&self.lang_select)
                                .w_full()
                                .with_size(size)
                                .disabled(!has_doc || is_umodel),
                        ),
                    )
                    .child(div().flex_1()),
            )
    }
}
