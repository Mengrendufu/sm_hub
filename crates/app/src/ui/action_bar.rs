use gpui_kit::assets::IconName as AssetIconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{SearchableVec, Select, SelectState};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, IndexPath, Sizable as _, Size, h_flex,
};
use gpui_kit::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionBarEvent {
    Undo,
    Redo,
    MoveUp,
    MoveDown,
}

impl EventEmitter<ActionBarEvent> for ActionBar {}

/// Application action-bar component positioned below the custom title bar.
pub struct ActionBar {
    language: Entity<SelectState<SearchableVec<&'static str>>>,
    can_undo: bool,
    can_redo: bool,
    can_move_up: bool,
    can_move_down: bool,
}

impl ActionBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let language = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(vec!["Rust", "C"]),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        Self {
            language,
            can_undo: false,
            can_redo: false,
            can_move_up: false,
            can_move_down: false,
        }
    }

    pub fn set_history_state(&mut self, can_undo: bool, can_redo: bool, cx: &mut Context<Self>) {
        if self.can_undo == can_undo && self.can_redo == can_redo {
            return;
        }
        self.can_undo = can_undo;
        self.can_redo = can_redo;
        cx.notify();
    }

    pub fn set_move_state(
        &mut self,
        can_move_up: bool,
        can_move_down: bool,
        cx: &mut Context<Self>,
    ) {
        if self.can_move_up == can_move_up && self.can_move_down == can_move_down {
            return;
        }
        self.can_move_up = can_move_up;
        self.can_move_down = can_move_down;
        cx.notify();
    }
}

impl Render for ActionBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let history_group = h_flex()
            .items_center()
            .gap_0()
            .child(
                Button::new("action-undo")
                    .icon(IconName::Undo2)
                    .tooltip("Undo")
                    .accessibility_label("Undo")
                    .ghost()
                    .with_size(Size::Small)
                    .disabled(!self.can_undo)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(ActionBarEvent::Undo);
                    })),
            )
            .child(
                Button::new("action-redo")
                    .icon(IconName::Redo2)
                    .tooltip("Redo")
                    .accessibility_label("Redo")
                    .ghost()
                    .with_size(Size::Small)
                    .disabled(!self.can_redo)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(ActionBarEvent::Redo);
                    })),
            );

        let move_group = h_flex()
            .items_center()
            .gap_0()
            .child(
                Button::new("action-move-up")
                    .icon(IconName::ArrowUp)
                    .tooltip("Move up")
                    .accessibility_label("Move up")
                    .ghost()
                    .with_size(Size::Small)
                    .disabled(!self.can_move_up)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(ActionBarEvent::MoveUp);
                    })),
            )
            .child(
                Button::new("action-move-down")
                    .icon(IconName::ArrowDown)
                    .tooltip("Move down")
                    .accessibility_label("Move down")
                    .ghost()
                    .with_size(Size::Small)
                    .disabled(!self.can_move_down)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(ActionBarEvent::MoveDown);
                    })),
            );

        let codegen_group = h_flex()
            .items_center()
            .gap_1()
            .child(
                Button::new("action-codegen")
                    .icon(AssetIconName::Code)
                    .tooltip("Generate code")
                    .accessibility_label("Generate code")
                    .ghost()
                    .with_size(Size::Small),
            )
            .child(
                Select::new(&self.language)
                    .id("action-language")
                    .accessibility_label("Code generation language")
                    .with_size(Size::Small)
                    .w(px(88.0)),
            );

        h_flex()
            .w_full()
            .h(px(30.0))
            .flex_none()
            .px_2()
            .items_center()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border)
            .child(history_group)
            .child(Separator::vertical().h(px(18.0)).mx(px(6.0)))
            .child(move_group)
            .child(Separator::vertical().h(px(18.0)).mx(px(6.0)))
            .child(codegen_group)
    }
}
