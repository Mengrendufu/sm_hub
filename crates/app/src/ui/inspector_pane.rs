use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::application::document_session::{DocumentSession, InspectorInfo};
use crate::application::model_editing::{InspectorEdit, InspectorEditControl, ModelEditKind};

enum EditorControl {
    Single(Entity<InputState>),
    Multi(Entity<TextareaState>),
    Select {
        state: Entity<SelectState<SearchableVec<String>>>,
        options: Vec<String>,
    },
}

impl EditorControl {
    fn value(&self, cx: &Context<InspectorPane>) -> String {
        match self {
            Self::Single(state) => state.read(cx).value().to_string(),
            Self::Multi(state) => state.read(cx).value().to_string(),
            Self::Select { state, .. } => {
                state.read(cx).selected_value().cloned().unwrap_or_default()
            }
        }
    }

    fn set_value(&self, value: String, window: &mut Window, cx: &mut Context<InspectorPane>) {
        match self {
            Self::Single(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Self::Multi(state) => state.update(cx, |state, cx| state.set_value(value, window, cx)),
            Self::Select { state, .. } => state.update(cx, |state, cx| {
                state.set_selected_value(&value, window, cx);
            }),
        }
    }

    fn matches_edit(&self, edit: &InspectorEdit) -> bool {
        match (self, &edit.control) {
            (Self::Single(_), InspectorEditControl::Text) => !edit.multiline,
            (Self::Multi(_), InspectorEditControl::Text) => edit.multiline,
            (Self::Select { options, .. }, InspectorEditControl::Select(new_options)) => {
                options == new_options
            }
            _ => false,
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
    field_error: Option<(ModelEditKind, String)>,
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
                this.field_error = None;
            }
            cx.notify();
        });
        Self {
            session,
            selected: None,
            editors: Vec::new(),
            editor_selection: None,
            editor_revision: 0,
            field_error: None,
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
        self.field_error = None;
        cx.notify();
    }

    fn commit_field(
        &mut self,
        selection_key: &str,
        target: ModelEditKind,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let result = self.session.update(cx, |session, cx| {
            session.apply_selection_edit(selection_key, target, value, cx)
        });
        self.field_error = result.err().map(|error| (target, error));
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
        match &edit.control {
            InspectorEditControl::Select(options) => {
                let selected_index = options
                    .iter()
                    .position(|option| option == &edit.value)
                    .map(IndexPath::new);
                let state = cx.new(|cx| {
                    SelectState::new(
                        SearchableVec::new(options.clone()),
                        selected_index,
                        window,
                        cx,
                    )
                });
                let sub = cx.subscribe_in(
                    &state,
                    window,
                    move |this, _state, event: &SelectEvent<SearchableVec<String>>, _window, cx| {
                        if let SelectEvent::Confirm(Some(value)) = event
                            && this.selected.as_deref() == Some(selection_key.as_str())
                        {
                            this.commit_field(&selection_key, target, value.clone(), cx);
                        }
                    },
                );
                FieldEditor {
                    label,
                    target,
                    multiline: false,
                    control: EditorControl::Select {
                        state,
                        options: options.clone(),
                    },
                    _sub: sub,
                }
            }
            InspectorEditControl::Text if multiline => {
                let state = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .soft_wrap(false)
                        .rows(multiline_rows(&label))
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
                        this.commit_field(&selection_key, target, value, cx);
                    },
                );
                FieldEditor {
                    label,
                    target,
                    multiline,
                    control: EditorControl::Multi(state),
                    _sub: sub,
                }
            }
            InspectorEditControl::Text => {
                let state =
                    cx.new(|cx| InputState::new(window, cx).default_value(edit.value.clone()));
                let sub = cx.subscribe_in(
                    &state,
                    window,
                    move |this, state, event: &InputEvent, _window, cx| {
                        let commit =
                            matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur);
                        if !commit || this.selected.as_deref() != Some(selection_key.as_str()) {
                            return;
                        }
                        let value = state.read(cx).value().to_string();
                        this.commit_field(&selection_key, target, value, cx);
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
        let mut failure: Option<(ModelEditKind, String)> = None;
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
            let result = self.session.update(cx, |session, cx| {
                session.apply_selection_edit(&key, editor.target, value, cx)
            });
            if let Err(error) = result {
                failure = Some((editor.target, error));
                break;
            }
        }
        self.field_error = failure;
        if let Some((_, error)) = &self.field_error {
            return Err(error.clone());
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
            self.field_error = None;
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
                        && editor.control.matches_edit(edit)
                });
        if !same_shape {
            self.editors.clear();
            self.field_error = None;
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
            self.field_error = None;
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

fn is_document_field(label: &str) -> bool {
    matches!(label, "Doc" | "Note" | "Code")
}

fn editor_display_label(label: &str) -> &str {
    if label.starts_with("Params (") {
        "Params"
    } else {
        label
    }
}

fn display_kind(kind: &str) -> &str {
    match kind {
        "tran" => "transition",
        other => other,
    }
}

fn inspector_identity(info: &InspectorInfo) -> (String, String) {
    let kind = info
        .fields
        .iter()
        .find(|(label, _)| label == "Kind")
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| {
            info.title
                .split_whitespace()
                .next()
                .unwrap_or("element")
                .to_string()
        });
    let raw_name = if let Some((_, name)) = info.fields.iter().find(|(label, _)| label == "Name") {
        name.clone()
    } else if let Some(name) = info.title.strip_prefix(&format!("{kind} ")) {
        name.to_string()
    } else if kind == "statechart" && info.title == "SM (statechart)" {
        "SM".to_string()
    } else {
        info.title.clone()
    };
    let shown_kind = display_kind(&kind);
    let name = if raw_name == kind || raw_name == shown_kind {
        String::new()
    } else {
        raw_name
    };
    (shown_kind.to_string(), name)
}

fn render_section_title(label: &'static str, theme: &gpui_kit::component::Theme) -> Div {
    h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_none()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(div().flex_1().h(px(1.0)).bg(theme.border.opacity(0.28)))
}

fn multiline_rows(label: &str) -> usize {
    match label {
        "Code" => 8,
        "Doc" | "Note" => 5,
        "Action" | "Guard" | "Prologue" | "Entry" | "Exit" => 4,
        _ => 5,
    }
}

fn editor_height(label: &str) -> f32 {
    match label {
        "Code" => 152.0,
        "Doc" | "Note" => 104.0,
        "Action" | "Guard" | "Prologue" | "Entry" | "Exit" => 88.0,
        _ => 104.0,
    }
}

fn render_editor_control(editor: &FieldEditor, theme: &gpui_kit::component::Theme) -> AnyElement {
    match &editor.control {
        EditorControl::Single(state) => Input::new(state)
            .w_full()
            .with_size(Size::Small)
            .bg(theme.muted)
            .border_color(theme.accent)
            .into_any_element(),
        EditorControl::Multi(state) => Textarea::new(state)
            .w_full()
            .h(px(editor_height(&editor.label)))
            .with_size(Size::Small)
            .bg(theme.muted)
            .border_color(theme.accent)
            .into_any_element(),
        EditorControl::Select { state, .. } => Select::new(state)
            .w_full()
            .with_size(Size::Small)
            .bg(theme.muted)
            .border_color(theme.accent)
            .into_any_element(),
    }
}

fn render_editor(
    editor: &FieldEditor,
    error: Option<&str>,
    theme: &gpui_kit::component::Theme,
) -> Div {
    let control = render_editor_control(editor, theme);
    let row = if editor.multiline {
        v_flex()
            .w_full()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(editor_display_label(&editor.label).to_string()),
            )
            .child(control)
    } else {
        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .w(px(72.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(editor_display_label(&editor.label).to_string()),
            )
            .child(div().flex_1().min_w(px(0.0)).child(control))
    };
    let mut field = v_flex().w_full().gap_1().child(row);
    if let Some(error) = error {
        field = field.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_xs()
                .text_color(theme.danger)
                .child(error.to_string()),
        );
    }
    field
}

fn render_editor_group(
    editors: &[FieldEditor],
    field_error: Option<&(ModelEditKind, String)>,
    title: &'static str,
    document: bool,
    theme: &gpui_kit::component::Theme,
) -> Option<Div> {
    let selected: Vec<&FieldEditor> = editors
        .iter()
        .filter(|editor| is_document_field(&editor.label) == document)
        .collect();
    if selected.is_empty() {
        return None;
    }
    let mut section = v_flex()
        .w_full()
        .gap_2()
        .child(render_section_title(title, theme));
    for editor in selected {
        let error = field_error
            .filter(|(target, _)| *target == editor.target)
            .map(|(_, error)| error.as_str());
        section = section.child(render_editor(editor, error, theme));
    }
    Some(section)
}

fn render_metadata(fields: &[(String, String)], theme: &gpui_kit::component::Theme) -> Option<Div> {
    let fields: Vec<_> = fields
        .iter()
        .filter(|(label, _)| label != "Kind" && label != "Name")
        .collect();
    if fields.is_empty() {
        return None;
    }
    let mut section = v_flex()
        .w_full()
        .gap_2()
        .child(render_section_title("METADATA", theme));
    for (label, value) in fields {
        section = section.child(
            h_flex()
                .w_full()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .w(px(72.0))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_xs()
                        .text_color(theme.foreground)
                        .child(value.clone()),
                ),
        );
    }
    Some(section)
}

fn render_info(
    info: &InspectorInfo,
    editors: &[FieldEditor],
    field_error: Option<&(ModelEditKind, String)>,
    dirty: bool,
    theme: &gpui_kit::component::Theme,
) -> Div {
    let (kind, name) = inspector_identity(info);
    let mut content = v_flex().w_full().gap_3().child(
        h_flex()
            .w_full()
            .items_center()
            .gap_2()
            .pb_2()
            .border_b_1()
            .border_color(theme.border.opacity(0.28))
            .child(
                div()
                    .flex_none()
                    .px_1p5()
                    .py(px(2.0))
                    .rounded(theme.radius)
                    .bg(theme.muted)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(kind.to_ascii_uppercase()),
            )
            .when(!name.is_empty(), |this| {
                this.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(name),
                )
            })
            .when(dirty, |this| {
                this.child(
                    div()
                        .flex_none()
                        .px_1p5()
                        .py(px(1.0))
                        .rounded(theme.radius)
                        .bg(theme.accent)
                        .text_xs()
                        .text_color(theme.accent_foreground)
                        .child("Modified"),
                )
            }),
    );

    if editors.is_empty() {
        content = content.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("No editable fields"),
        );
    } else if let Some(section) =
        render_editor_group(editors, field_error, "PROPERTIES", false, theme)
    {
        content = content.child(section);
    }
    if editors
        .iter()
        .any(|editor| is_document_field(&editor.label))
        && let Some(section) =
            render_editor_group(editors, field_error, "DOCUMENTATION", true, theme)
    {
        content = content.child(section);
    }

    let metadata = info
        .fields
        .iter()
        .filter(|(label, _)| {
            label != "Kind"
                && label != "Name"
                && !info.edits.iter().any(|edit| edit.label == *label)
        })
        .cloned()
        .collect::<Vec<_>>();
    if let Some(section) = render_metadata(&metadata, theme) {
        content = content.child(section);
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
        let dirty = self.session.read(cx).dirty();
        self.sync_editors(info.as_ref(), revision, window, cx);
        let theme = cx.theme().clone();

        let scroll = v_flex()
            .id("inspector-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_3();

        match info {
            Some(info) => {
                let content = render_info(
                    &info,
                    &self.editors,
                    self.field_error.as_ref(),
                    dirty,
                    &theme,
                );
                v_flex()
                    .size_full()
                    .bg(theme.sidebar)
                    .rounded(theme.radius_lg)
                    .child(scroll.child(content))
            }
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

#[cfg(test)]
mod tests {
    use super::{editor_display_label, inspector_identity};
    use crate::application::document_session::InspectorInfo;

    #[test]
    fn inspector_identity_splits_kind_and_name() {
        let info = InspectorInfo {
            title: "operation run".into(),
            fields: vec![
                ("Kind".into(), "operation".into()),
                ("Name".into(), "run".into()),
            ],
            edits: Vec::new(),
        };
        assert_eq!(
            inspector_identity(&info),
            ("operation".into(), "run".into())
        );

        let sm = InspectorInfo {
            title: "SM (statechart)".into(),
            fields: vec![("Kind".into(), "statechart".into())],
            edits: Vec::new(),
        };
        assert_eq!(inspector_identity(&sm).1, "SM");
    }

    #[test]
    fn params_label_is_compacted_for_inspector_rows() {
        assert_eq!(editor_display_label("Params (name: type, ...)"), "Params");
        assert_eq!(editor_display_label("Return type"), "Return type");
    }
}
