use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ui::app_state::AppState;
use crate::ui::editor_sync::sync_editor_text;
use crate::application::contracts::{Command, FieldError, InspectorInfo, NodeId, PendingEdit};
use crate::application::model_core::{DiagnosticSeverity, ModelDiagnostic};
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

    fn set_value(&self, value: &str, window: &mut Window, cx: &mut Context<InspectorPane>) {
        match self {
            Self::Single(state) => state.update(cx, |state, cx| {
                sync_editor_text(state, value, window, cx);
            }),
            Self::Multi(state) => state.update(cx, |state, cx| {
                sync_editor_text(state, value, window, cx);
            }),
            Self::Select { state, .. } => state.update(cx, |state, cx| {
                state.set_selected_value(&value.to_string(), window, cx);
            }),
        }
    }

    fn focus(&self, window: &mut Window, cx: &mut Context<InspectorPane>) {
        match self {
            Self::Single(state) => state.update(cx, |state, cx| state.focus(window, cx)),
            Self::Multi(state) => state.update(cx, |state, cx| state.focus(window, cx)),
            Self::Select { .. } => {}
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

#[derive(Clone)]
struct PendingFieldFocus {
    node: NodeId,
    label: String,
}

/// Right dock: properties of the selected model element, including editable
/// fields provided by the backend model-editing layer.
pub struct InspectorPane {
    app: Entity<AppState>,
    editors: Vec<FieldEditor>,
    editor_selection: Option<NodeId>,
    editor_revision: u64,
    pending_focus: Option<PendingFieldFocus>,
    _observe: Subscription,
}

impl InspectorPane {
    pub fn new(app: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&app, |_, _, cx| cx.notify());
        Self {
            app,
            editors: Vec::new(),
            editor_selection: None,
            editor_revision: 0,
            pending_focus: None,
            _observe: observe,
        }
    }

    pub fn request_focus(&mut self, node: NodeId, label: String, cx: &mut Context<Self>) {
        self.pending_focus = Some(PendingFieldFocus { node, label });
        cx.notify();
    }

    fn commit_field(
        &mut self,
        node: NodeId,
        target: ModelEditKind,
        value: String,
        cx: &mut Context<Self>,
    ) {
        let _ = self.app.update(cx, |app, cx| {
            app.dispatch(Command::CommitField { node, target, value }, cx)
        });
        cx.notify();
    }

    fn selection_is_current(&self, node: NodeId, cx: &Context<Self>) -> bool {
        self.editor_selection == Some(node)
            && self.app.read(cx).edit_projection().selected == Some(node)
    }

    fn build_editor(
        node: NodeId,
        edit: &InspectorEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldEditor {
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
                            && this.selection_is_current(node, cx)
                        {
                            this.commit_field(node, target, value.clone(), cx);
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
                        if !commit {
                            return;
                        }
                        if !this.selection_is_current(node, cx) {
                            return;
                        }
                        let value = state.read(cx).value().to_string();
                        this.commit_field(node, target, value, cx);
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
                        if !commit {
                            return;
                        }
                        if !this.selection_is_current(node, cx) {
                            return;
                        }
                        let value = state.read(cx).value().to_string();
                        this.commit_field(node, target, value, cx);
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

    /// Collect uncommitted values from the visible Inspector editors so the
    /// shell can pass them to Save/SaveAs (Ctrl-S) in one backend command.
    pub fn pending_edits(&self, cx: &Context<Self>) -> Vec<PendingEdit> {
        let projection = self.app.read(cx).edit_projection();
        let (Some(node), Some(info)) = (projection.selected, projection.info.as_ref()) else {
            return Vec::new();
        };
        if self.editor_selection != Some(node) {
            return Vec::new();
        }
        let mut pending = Vec::new();
        for editor in &self.editors {
            let value = editor.control.value(cx);
            let original = info
                .edits
                .iter()
                .find(|edit| edit.target == editor.target)
                .map(|edit| edit.value.as_str())
                .unwrap_or("");
            if value != original {
                pending.push(PendingEdit {
                    node,
                    target: editor.target,
                    value,
                });
            }
        }
        pending
    }

    fn sync_editors(
        &mut self,
        selected: Option<NodeId>,
        info: Option<&InspectorInfo>,
        revision: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = info else {
            self.editors.clear();
            self.editor_selection = None;
            self.editor_revision = revision;
            return;
        };
        let Some(node) = selected else {
            self.editors.clear();
            self.editor_selection = None;
            self.editor_revision = revision;
            return;
        };
        let same_shape = self.editor_selection == Some(node)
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
            for edit in &info.edits {
                self.editors
                    .push(Self::build_editor(node, edit, window, cx));
            }
            self.editor_selection = Some(node);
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
                    editor.control.set_value(&edit.value, window, cx);
                }
            }
            self.editor_revision = revision;
        }
    }

    fn apply_pending_focus(
        &mut self,
        selected: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pending) = self.pending_focus.clone() else {
            return;
        };
        if selected != Some(pending.node) {
            self.pending_focus = None;
            return;
        }
        if self.editor_selection != Some(pending.node) {
            return;
        }
        if !self
            .editors
            .iter()
            .any(|editor| editor.label == pending.label)
        {
            self.pending_focus = None;
            return;
        }
        self.pending_focus = None;
        cx.defer_in(window, move |this, window, cx| {
            if !this.selection_is_current(pending.node, cx) {
                return;
            }
            let Some(editor) = this
                .editors
                .iter()
                .find(|editor| editor.label == pending.label)
            else {
                return;
            };
            editor.control.focus(window, cx);
        });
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

fn inspector_identity(info: &InspectorInfo) -> String {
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
    display_kind(&kind).to_string()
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
        "Code" => 10,
        "Doc" | "Note" => 6,
        "Action" | "Guard" | "Prologue" | "Entry" | "Exit" => 5,
        _ => 6,
    }
}

fn editor_height(label: &str) -> f32 {
    match label {
        "Code" => 184.0,
        "Doc" | "Note" => 132.0,
        "Action" | "Guard" | "Prologue" | "Entry" | "Exit" => 112.0,
        _ => 132.0,
    }
}

fn render_editor_control(editor: &FieldEditor, theme: &gpui_kit::component::Theme) -> AnyElement {
    match &editor.control {
        EditorControl::Single(state) => Input::new(state)
            .w_full()
            .h(px(32.0))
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
    field_error: Option<&FieldError>,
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
            .filter(|error| error.target == editor.target)
            .map(|error| error.message.as_str());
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
    field_error: Option<&FieldError>,
    dirty: bool,
    theme: &gpui_kit::component::Theme,
) -> Div {
    let kind = inspector_identity(info);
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

fn render_info_panel(
    diagnostics: &[ModelDiagnostic],
    theme: &gpui_kit::component::Theme,
) -> Div {
    let header = h_flex()
        .flex_none()
        .w_full()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted_foreground)
        .child("INFO")
        .child(div().flex_1().h(px(1.0)).bg(theme.border.opacity(0.28)))
        .child(format!("Diagnostics: {}", diagnostics.len()));

    let mut list = v_flex()
        .id("inspector-info-scroll")
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .w_full()
        .overflow_scroll()
        .p_2()
        .gap_1();
    if diagnostics.is_empty() {
        list = list.child(
            div()
                .whitespace_nowrap()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("No diagnostics"),
        );
    } else {
        let warning_color: gpui_kit::Hsla = rgb(0xe0b878).into();
        for diagnostic in diagnostics {
            let (label, color) = match diagnostic.severity {
                DiagnosticSeverity::Error => ("ERROR", theme.danger),
                DiagnosticSeverity::Warning => ("WARN", warning_color),
            };
            list = list.child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .whitespace_nowrap()
                    .child(div().flex_none().text_xs().text_color(color).child(label))
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_xs()
                            .text_color(color)
                            .child(format!("L{}: {}", diagnostic.line, diagnostic.message)),
                    ),
            );
        }
    }

    v_flex()
        .flex_none()
        .w_full()
        .h(px(140.0))
        .border_t_1()
        .border_color(theme.border.opacity(0.28))
        .child(header)
        .child(list)
}

impl Render for InspectorPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let projection = self.app.read(cx).edit_projection();
        let has_document = projection.has_document;
        let selected = projection.selected;
        let info = projection.info;
        let dirty = projection.dirty;
        let revision = projection.revision;
        let field_error = projection.field_error;
        let diagnostics = projection.diagnostics;
        self.sync_editors(selected, info.as_ref(), revision, window, cx);
        self.apply_pending_focus(selected, window, cx);
        let theme = cx.theme().clone();

        let scroll = v_flex()
            .id("inspector-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .p_2()
            .gap_3();

        let body = match info {
            Some(info) => scroll.child(render_info(
                &info,
                &self.editors,
                field_error.as_ref(),
                dirty,
                &theme,
            )),
            None => {
                let hint = if has_document {
                    "Select a node in the Outline."
                } else {
                    "No model open — use New… or Open…"
                };
                scroll.child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(hint),
                )
            }
        };

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .rounded(theme.radius_lg)
            .child(body)
            .child(render_info_panel(&diagnostics, &theme))
    }
}

#[cfg(test)]
mod tests {
    use super::{editor_display_label, inspector_identity};
    use crate::application::contracts::InspectorInfo;

    #[test]
    fn inspector_identity_uses_kind_label() {
        let info = InspectorInfo {
            title: "operation run".into(),
            fields: vec![
                ("Kind".into(), "operation".into()),
                ("Name".into(), "run".into()),
            ],
            edits: Vec::new(),
        };
        assert_eq!(inspector_identity(&info), "operation");

        let sm = InspectorInfo {
            title: "SM (statechart)".into(),
            fields: vec![("Kind".into(), "statechart".into())],
            edits: Vec::new(),
        };
        assert_eq!(inspector_identity(&sm), "statechart");
    }

    #[test]
    fn params_label_is_compacted_for_inspector_rows() {
        assert_eq!(editor_display_label("Params (name: type, ...)"), "Params");
        assert_eq!(editor_display_label("Return type"), "Return type");
    }
}
