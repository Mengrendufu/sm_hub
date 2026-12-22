use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

use crate::application::document_session::{DocumentSession, InspectorInfo};
use crate::application::model_editing::{InspectorEdit, ModelEditKind};

enum EditorControl {
    Single(Entity<InputState>),
    Multi(Entity<TextareaState>),
}

impl EditorControl {
    fn value(&self, cx: &Context<InspectorPane>) -> String {
        match self {
            Self::Single(state) => state.read(cx).value().to_string(),
            Self::Multi(state) => state.read(cx).value().to_string(),
        }
    }

    fn set_value(&self, value: String, window: &mut Window, cx: &mut Context<InspectorPane>) {
        match self {
            Self::Single(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Self::Multi(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
        }
    }
}

struct FieldEditor {
    label: String,
    target: ModelEditKind,
    multiline: bool,
    control: EditorControl,
    _sub: Subscription,
}

/// Right dock: properties of the selected model element, including editable
/// fields provided by the backend model-editing layer.
pub struct InspectorPane {
    session: Entity<DocumentSession>,
    selected: Option<String>,
    editors: Vec<FieldEditor>,
    editor_selection: Option<String>,
    editor_revision: u64,
    _observe: Subscription,
}

impl InspectorPane {
    pub fn new(session: Entity<DocumentSession>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&session, |this, session, cx| {
            let stale = this
                .selected
                .as_ref()
                .is_some_and(|key| session.read(cx).selection_info(key).is_none());
            if stale {
                this.selected = None;
                this.editors.clear();
                this.editor_selection = None;
            }
            cx.notify();
        });
        Self {
            session,
            selected: None,
            editors: Vec::new(),
            editor_selection: None,
            editor_revision: 0,
            _observe: observe,
        }
    }

    pub fn set_selected(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        if self.selected == key {
            return;
        }
        self.selected = key;
        self.editors.clear();
        self.editor_selection = None;
        cx.notify();
    }

    fn build_editor(
        selection: &str,
        edit: &InspectorEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldEditor {
        let selection_key = selection.to_string();
        let target = edit.target;
        let label = edit.label.clone();
        let multiline = edit.multiline;
        if multiline {
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 6)
                    .default_value(edit.value.clone())
            });
            let sub = cx.subscribe_in(
                &state,
                window,
                move |this, state, event: &InputEvent, _window, cx| {
                    let commit = match event {
                        InputEvent::Blur => true,
                        InputEvent::PressEnter { secondary, .. } => *secondary,
                        _ => false,
                    };
                    if !commit || this.selected.as_deref() != Some(selection_key.as_str()) {
                        return;
                    }
                    let value = state.read(cx).value().to_string();
                    let _ = this.session.update(cx, |session, cx| {
                        session.apply_selection_edit(&selection_key, target, value, cx)
                    });
                },
            );
            FieldEditor {
                label,
                target,
                multiline,
                control: EditorControl::Multi(state),
                _sub: sub,
            }
        } else {
            let state = cx.new(|cx| InputState::new(window, cx).default_value(edit.value.clone()));
            let sub = cx.subscribe_in(
                &state,
                window,
                move |this, state, event: &InputEvent, _window, cx| {
                    let commit = matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur);
                    if !commit || this.selected.as_deref() != Some(selection_key.as_str()) {
                        return;
                    }
                    let value = state.read(cx).value().to_string();
                    let _ = this.session.update(cx, |session, cx| {
                        session.apply_selection_edit(&selection_key, target, value, cx)
                    });
                },
            );
            FieldEditor {
                label,
                target,
                multiline,
                control: EditorControl::Single(state),
                _sub: sub,
            }
        }
    }

    /// Apply any pending values from the visible Inspector editors before a
    /// document save. This is needed when Ctrl-S is pressed while a field
    /// still owns keyboard focus and has not emitted Enter or Blur yet.
    pub fn commit_pending(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(key) = self.selected.clone() else {
            return Ok(());
        };
        let Some(info) = self.session.read(cx).selection_info(&key) else {
            return Ok(());
        };
        for editor in &self.editors {
            let value = editor.control.value(cx);
            let original = info
                .edits
                .iter()
                .find(|edit| edit.target == editor.target)
                .map(|edit| edit.value.as_str())
                .unwrap_or("");
            if value == original {
                continue;
            }
            self.session.update(cx, |session, cx| {
                session.apply_selection_edit(&key, editor.target, value, cx)
            })?;
        }
        Ok(())
    }

    fn sync_editors(
        &mut self,
        info: Option<&InspectorInfo>,
        revision: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selection = self.selected.clone();
        let Some(info) = info else {
            self.editors.clear();
            self.editor_selection = None;
            self.editor_revision = revision;
            return;
        };
        let same_shape = self.editor_selection == selection
            && self.editors.len() == info.edits.len()
            && self
                .editors
                .iter()
                .zip(info.edits.iter())
                .all(|(editor, edit)| {
                    editor.target == edit.target
                        && editor.label == edit.label
                        && editor.multiline == edit.multiline
                });
        if !same_shape {
            self.editors.clear();
            let Some(selection) = selection else {
                self.editor_selection = None;
                self.editor_revision = revision;
                return;
            };
            for edit in &info.edits {
                self.editors
                    .push(Self::build_editor(&selection, edit, window, cx));
            }
            self.editor_selection = Some(selection);
            self.editor_revision = revision;
            return;
        }
        if self.editor_revision != revision {
            for edit in &info.edits {
                if let Some(editor) = self
                    .editors
                    .iter()
                    .find(|editor| editor.target == edit.target)
                    && editor.control.value(cx) != edit.value
                {
                    editor.control.set_value(edit.value.clone(), window, cx);
                }
            }
            self.editor_revision = revision;
        }
    }
}

fn render_editors(editors: &[FieldEditor], theme: &gpui_kit::component::Theme) -> Div {
    let mut section = v_flex()
        .w_full()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("EDIT"),
        )
        .child(div().text_xs().text_color(theme.muted_foreground).child(
            "Enter or leave a field to apply into the working model. Ctrl-S writes the file.",
        ));
    for editor in editors {
        let control = match &editor.control {
            EditorControl::Single(state) => Input::new(state).w_full().into_any_element(),
            EditorControl::Multi(state) => {
                Textarea::new(state).w_full().h(px(72.0)).into_any_element()
            }
        };
        section = section.child(
            v_flex()
                .w_full()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(editor.label.clone()),
                )
                .child(control),
        );
    }
    section
}

fn render_info(
    info: &InspectorInfo,
    editors: &[FieldEditor],
    theme: &gpui_kit::component::Theme,
) -> Div {
    let mut content = v_flex().w_full().gap_2().child(
        div()
            .text_sm()
            .font_weight(FontWeight::BOLD)
            .text_color(theme.foreground)
            .child(info.title.clone()),
    );
    if !editors.is_empty() {
        content = content.child(render_editors(editors, theme));
    }
    for (label, value) in &info.fields {
        if info.edits.iter().any(|edit| edit.label == *label) {
            continue;
        }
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let revision = self.session.read(cx).revision();
        let has_document = self.session.read(cx).has_document();
        let info = self
            .selected
            .as_deref()
            .and_then(|key| self.session.read(cx).selection_info(key));
        self.sync_editors(info.as_ref(), revision, window, cx);
        let theme = cx.theme();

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
                .child(scroll.child(render_info(&info, &self.editors, &theme))),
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
