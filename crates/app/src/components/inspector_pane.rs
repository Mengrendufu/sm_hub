use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Size, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::machines::inspector_flow::InspectorFlow;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionInfo {
    pub id: String,
    pub tag: String,
    pub title: String,
    pub name: String,
    pub editable_name: bool,
    pub cls: String,
    pub state_name: String,
    pub line: usize,
    // state
    pub super_name: String,
    pub super_options: Vec<String>,
    pub prologue: String,
    pub entry: String,
    pub exit: String,
    pub history_type: String,
    pub has_initial: bool,
    pub initial_target: String,
    pub initial_targets: Vec<String>,
    pub state_target_options: Vec<String>,
    // tran / choice / else / initial / history
    pub trig: String,
    pub action: String,
    pub guard: String,
    pub target: String,
    pub via: String,
    pub has_choices: bool,
    pub child_has_choice: bool,
    pub child_has_else: bool,
    pub nth: usize,
    pub tran_index: usize,
    pub branch_role: String,
    // attribute / operation / statechart
    pub type_name: String,
    pub op_code: String,
    pub evt_type: String,
    pub has_statechart: bool,
    // umodel
    pub umodel_role: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectorOp {
    RenameName {
        new_name: String,
    },
    SetSuper {
        super_state: Option<String>,
    },
    SyncStateBlock {
        kind: String,
        content: String,
    },
    SetHistory {
        history_type: Option<String>,
    },
    SetInitialTarget {
        target: String,
    },
    AddTran {
        trig: String,
        target: Option<String>,
    },
    AddChildState {
        name: String,
    },
    MoveState {
        dir: i32,
    },
    SetTrig {
        trig: String,
    },
    SyncAction {
        content: String,
    },
    SyncOpCode {
        content: String,
    },
    SetGuard {
        guard: String,
    },
    Connect {
        target: Option<String>,
        via_history: bool,
    },
    AddBranch {
        guard: Option<String>,
    },
    MoveBranch {
        dir: i32,
    },
    MoveTran {
        dir: i32,
    },
    SetType {
        value: String,
    },
    AddStatechart,
    DeleteMember,
    MoveAttribute {
        dir: i32,
    },
    SetEvt {
        evt: Option<String>,
    },
    UmodelRename {
        new_name: String,
    },
    UmodelSetKind {
        kind: String,
    },
    UmodelSetNote {
        note: String,
    },
    UmodelSetInterfaceRole {
        role: String,
    },
    UmodelSetRelKind {
        kind: String,
    },
    UmodelSetRelLabel {
        label: String,
    },
    UmodelSetRelNote {
        note: String,
    },
    UmodelSetMemberType {
        type_name: String,
    },
    UmodelMove {
        dir: i32,
    },
    UmodelMoveRel {
        dir: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectorEvent {
    Op(InspectorOp),
}

pub struct InspectorPane {
    flow: InspectorFlow,
    target: Option<SelectionInfo>,
    name_input: Entity<InputState>,
    trig_input: Entity<InputState>,
    type_input: Entity<InputState>,
    evt_input: Entity<InputState>,
    new_trig_input: Entity<InputState>,
    new_state_input: Entity<InputState>,
    prologue_input: Entity<TextareaState>,
    entry_input: Entity<TextareaState>,
    exit_input: Entity<TextareaState>,
    action_input: Entity<TextareaState>,
    op_code_input: Entity<TextareaState>,
    guard_input: Entity<TextareaState>,
    new_guard_input: Entity<TextareaState>,
    super_select: Entity<SelectState<SearchableVec<String>>>,
    target_select: Entity<SelectState<SearchableVec<String>>>,
    new_target_select: Entity<SelectState<SearchableVec<String>>>,
    new_tran_target: String,
    _subs: Vec<Subscription>,
}

impl EventEmitter<InspectorEvent> for InspectorPane {}

fn parse_target_option(v: &str) -> (Option<String>, bool) {
    if v == "(internal)" {
        return (None, false);
    }
    if let Some(s) = v.strip_suffix(" (via history)") {
        return (Some(s.to_string()), true);
    }
    (Some(v.to_string()), false)
}

fn lbl(text: &str) -> Div {
    div().text_sm().child(text.to_string())
}

fn set_input_value(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<InspectorPane>,
) {
    if input.read(cx).value().as_ref() != value {
        input.update(cx, |st, cx| st.set_value(value, window, cx));
    }
}

fn set_textarea_value(
    input: &Entity<TextareaState>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<InspectorPane>,
) {
    if input.read(cx).value().as_ref() != value {
        input.update(cx, |st, cx| st.set_value(value, window, cx));
    }
}

#[derive(Clone, Copy)]
enum CommitField {
    Name,
    Trig,
    Type,
    Evt,
    Prologue,
    Entry,
    Exit,
    Action,
    OpCode,
    Guard,
}

fn commit_field(this: &mut InspectorPane, field: CommitField, cx: &mut Context<InspectorPane>) {
    let Some(info) = this.target.as_ref() else {
        return;
    };
    let tag = info.tag.clone();
    let op = match field {
        CommitField::Name => {
            let new_name = this.name_input.read(cx).value().trim().to_string();
            if matches!(tag.as_str(), "umodel" | "umodel_attr" | "umodel_op") {
                InspectorOp::UmodelRename { new_name }
            } else {
                if !info.editable_name {
                    return;
                }
                InspectorOp::RenameName { new_name }
            }
        }
        CommitField::Trig => {
            let trig = this.trig_input.read(cx).value().trim().to_string();
            if tag == "umodel_rel" {
                InspectorOp::UmodelSetRelLabel { label: trig }
            } else {
                if tag != "tran" {
                    return;
                }
                InspectorOp::SetTrig { trig }
            }
        }
        CommitField::Type => {
            let value = this.type_input.read(cx).value().trim().to_string();
            if matches!(tag.as_str(), "umodel_attr" | "umodel_op") {
                InspectorOp::UmodelSetMemberType { type_name: value }
            } else {
                if !matches!(tag.as_str(), "attribute" | "operation") {
                    return;
                }
                InspectorOp::SetType { value }
            }
        }
        CommitField::Evt => {
            if tag != "statechart" {
                return;
            }
            let raw = this.evt_input.read(cx).value().trim().to_string();
            InspectorOp::SetEvt {
                evt: if raw.is_empty() { None } else { Some(raw) },
            }
        }
        CommitField::Prologue => {
            if tag != "state" {
                return;
            }
            let content = this.prologue_input.read(cx).value().to_string();
            InspectorOp::SyncStateBlock {
                kind: "prologue".to_string(),
                content,
            }
        }
        CommitField::Entry => {
            if !(tag == "state" || tag == "entry") {
                return;
            }
            let content = this.entry_input.read(cx).value().to_string();
            InspectorOp::SyncStateBlock {
                kind: "entry".to_string(),
                content,
            }
        }
        CommitField::Exit => {
            if !(tag == "state" || tag == "exit") {
                return;
            }
            let content = this.exit_input.read(cx).value().to_string();
            InspectorOp::SyncStateBlock {
                kind: "exit".to_string(),
                content,
            }
        }
        CommitField::Action => {
            let content = this.action_input.read(cx).value().to_string();
            if tag == "umodel" {
                InspectorOp::UmodelSetNote { note: content }
            } else if tag == "umodel_rel" {
                InspectorOp::UmodelSetRelNote { note: content }
            } else {
                if !matches!(
                    tag.as_str(),
                    "tran" | "choice" | "else" | "initial" | "history"
                ) {
                    return;
                }
                InspectorOp::SyncAction { content }
            }
        }
        CommitField::OpCode => {
            if tag != "operation" {
                return;
            }
            let content = this.op_code_input.read(cx).value().to_string();
            InspectorOp::SyncOpCode { content }
        }
        CommitField::Guard => {
            if tag != "choice" {
                return;
            }
            let guard = this.guard_input.read(cx).value().to_string();
            InspectorOp::SetGuard { guard }
        }
    };
    cx.emit(InspectorEvent::Op(op));
}

fn subscribe_commit<E>(
    entity: &Entity<E>,
    window: &Window,
    field: CommitField,
    multiline: bool,
    cx: &mut Context<InspectorPane>,
) -> Subscription
where
    E: EventEmitter<InputEvent> + 'static,
{
    cx.subscribe_in(entity, window, move |this, _, event: &InputEvent, _, cx| {
        if let InputEvent::PressEnter { secondary, shift } = event {
            if *shift {
                return;
            }
            if multiline && !*secondary {
                return;
            }
            if !multiline && *secondary {
                return;
            }
            commit_field(this, field, cx);
        }
    })
}

impl InspectorPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("name"));
        let trig_input = cx.new(|cx| InputState::new(window, cx).placeholder("SIG, or A, B"));
        let type_input = cx.new(|cx| InputState::new(window, cx).placeholder("type"));
        let evt_input = cx.new(|cx| InputState::new(window, cx).placeholder("default: <Class>Evt"));
        let new_trig_input = cx.new(|cx| InputState::new(window, cx).placeholder("new trigger"));
        let new_state_input = cx.new(|cx| InputState::new(window, cx).placeholder("newState"));
        let prologue_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(3)
                .placeholder("// prologue")
        });
        let entry_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(3)
                .placeholder("// entry action")
        });
        let exit_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(3)
                .placeholder("// exit action")
        });
        let action_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(3)
                .placeholder("// action")
        });
        let op_code_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(4)
                .placeholder("// operation body")
        });
        let guard_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(2)
                .placeholder("// guard")
        });
        let new_guard_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .soft_wrap(false)
                .rows(2)
                .placeholder("// new guard")
        });
        let super_select = cx
            .new(|cx| SelectState::new(SearchableVec::new(Vec::<String>::new()), None, window, cx));
        let target_select = cx
            .new(|cx| SelectState::new(SearchableVec::new(Vec::<String>::new()), None, window, cx));
        let new_target_select = cx
            .new(|cx| SelectState::new(SearchableVec::new(Vec::<String>::new()), None, window, cx));

        let mut subs = Vec::new();
        let track = |input: &Entity<InputState>, cx: &mut Context<Self>| -> Subscription {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.flow.edit();
                    cx.notify();
                }
            })
        };
        subs.push(track(&name_input, cx));
        subs.push(track(&trig_input, cx));
        subs.push(track(&type_input, cx));
        subs.push(track(&evt_input, cx));
        let track_ta = |input: &Entity<TextareaState>, cx: &mut Context<Self>| -> Subscription {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.flow.edit();
                    cx.notify();
                }
            })
        };
        subs.push(track_ta(&prologue_input, cx));
        subs.push(track_ta(&entry_input, cx));
        subs.push(track_ta(&exit_input, cx));
        subs.push(track_ta(&action_input, cx));
        subs.push(track_ta(&op_code_input, cx));
        subs.push(track_ta(&guard_input, cx));

        // Enter (inputs) / Ctrl+Enter (code blocks) commits edits.
        subs.push(subscribe_commit(
            &name_input,
            window,
            CommitField::Name,
            false,
            cx,
        ));
        subs.push(subscribe_commit(
            &trig_input,
            window,
            CommitField::Trig,
            false,
            cx,
        ));
        subs.push(subscribe_commit(
            &type_input,
            window,
            CommitField::Type,
            false,
            cx,
        ));
        subs.push(subscribe_commit(
            &evt_input,
            window,
            CommitField::Evt,
            false,
            cx,
        ));
        subs.push(subscribe_commit(
            &prologue_input,
            window,
            CommitField::Prologue,
            true,
            cx,
        ));
        subs.push(subscribe_commit(
            &entry_input,
            window,
            CommitField::Entry,
            true,
            cx,
        ));
        subs.push(subscribe_commit(
            &exit_input,
            window,
            CommitField::Exit,
            true,
            cx,
        ));
        subs.push(subscribe_commit(
            &action_input,
            window,
            CommitField::Action,
            true,
            cx,
        ));
        subs.push(subscribe_commit(
            &op_code_input,
            window,
            CommitField::OpCode,
            true,
            cx,
        ));
        subs.push(subscribe_commit(
            &guard_input,
            window,
            CommitField::Guard,
            true,
            cx,
        ));

        subs.push(cx.subscribe(
            &super_select,
            |this, _, event: &SelectEvent<SearchableVec<String>>, cx| {
                let SelectEvent::Confirm(Some(v)) = event else {
                    return;
                };
                if this
                    .target
                    .as_ref()
                    .map(|t| t.tag == "state")
                    .unwrap_or(false)
                {
                    let super_state = if v == "(top-level)" {
                        None
                    } else {
                        Some(v.clone())
                    };
                    cx.emit(InspectorEvent::Op(InspectorOp::SetSuper { super_state }));
                }
            },
        ));
        subs.push(cx.subscribe(
            &target_select,
            |this, _, event: &SelectEvent<SearchableVec<String>>, cx| {
                let SelectEvent::Confirm(Some(v)) = event else {
                    return;
                };
                let Some(info) = this.target.as_ref() else {
                    return;
                };
                let op = match info.tag.as_str() {
                    "statechart" | "state" | "initial" => {
                        InspectorOp::SetInitialTarget { target: v.clone() }
                    }
                    "history" => InspectorOp::Connect {
                        target: Some(v.clone()),
                        via_history: false,
                    },
                    "tran" | "choice" | "else" => {
                        let (target, via_history) = parse_target_option(v);
                        InspectorOp::Connect {
                            target,
                            via_history,
                        }
                    }
                    _ => return,
                };
                cx.emit(InspectorEvent::Op(op));
            },
        ));

        subs.push(cx.subscribe(
            &new_target_select,
            |this, _, event: &SelectEvent<SearchableVec<String>>, cx| {
                if let SelectEvent::Confirm(Some(v)) = event {
                    this.new_tran_target = v.clone();
                    cx.notify();
                }
            },
        ));

        Self {
            flow: InspectorFlow::new(),
            target: None,
            name_input,
            trig_input,
            type_input,
            evt_input,
            new_trig_input,
            new_state_input,
            prologue_input,
            entry_input,
            exit_input,
            action_input,
            op_code_input,
            guard_input,
            new_guard_input,
            super_select,
            target_select,
            new_target_select,
            new_tran_target: "(internal)".to_string(),
            _subs: subs,
        }
    }

    pub fn set_target(
        &mut self,
        target: Option<SelectionInfo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = target.clone() else {
            self.target = None;
            self.flow.reset();
            cx.notify();
            return;
        };
        let target_changed = self
            .target
            .as_ref()
            .map(|t| t.id != info.id)
            .unwrap_or(true);
        set_input_value(&self.name_input, info.name.as_str(), window, cx);
        set_input_value(&self.trig_input, info.trig.as_str(), window, cx);
        set_input_value(&self.type_input, info.type_name.as_str(), window, cx);
        set_input_value(&self.evt_input, info.evt_type.as_str(), window, cx);
        if target_changed {
            set_input_value(&self.new_trig_input, "", window, cx);
            set_input_value(&self.new_state_input, "", window, cx);
            set_textarea_value(&self.new_guard_input, "", window, cx);
        }
        set_textarea_value(&self.prologue_input, info.prologue.as_str(), window, cx);
        set_textarea_value(&self.entry_input, info.entry.as_str(), window, cx);
        set_textarea_value(&self.exit_input, info.exit.as_str(), window, cx);
        set_textarea_value(&self.action_input, info.action.as_str(), window, cx);
        set_textarea_value(&self.op_code_input, info.op_code.as_str(), window, cx);
        set_textarea_value(&self.guard_input, info.guard.as_str(), window, cx);

        let super_items = if info.tag == "state" {
            info.super_options.clone()
        } else {
            Vec::new()
        };
        let super_selected = if info.super_name.is_empty() {
            "(top-level)".to_string()
        } else {
            info.super_name.clone()
        };
        self.super_select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(super_items), window, cx);
            state.set_selected_value(&super_selected, window, cx);
        });

        let (target_items, target_selected) = match info.tag.as_str() {
            "statechart" | "state" => (info.initial_targets.clone(), info.initial_target.clone()),
            "tran" | "choice" | "else" => {
                let mut items = vec!["(internal)".to_string()];
                items.extend(info.state_target_options.iter().cloned());
                let selected = if info.target.is_empty() {
                    "(internal)".to_string()
                } else if info.via == "history" {
                    format!("{} (via history)", info.target)
                } else {
                    info.target.clone()
                };
                (items, selected)
            }
            "initial" | "history" => (info.initial_targets.clone(), info.target.clone()),
            _ => (Vec::new(), String::new()),
        };
        self.target_select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(target_items), window, cx);
            state.set_selected_value(&target_selected, window, cx);
        });

        if target_changed || self.new_tran_target.is_empty() {
            let mut new_items = vec!["(internal)".to_string()];
            new_items.extend(
                info.state_target_options
                    .iter()
                    .filter(|s| !s.ends_with(" (via history)"))
                    .cloned(),
            );
            self.new_target_select.update(cx, |state, cx| {
                state.set_items(SearchableVec::new(new_items), window, cx);
                state.set_selected_value(&"(internal)".to_string(), window, cx);
            });
            self.new_tran_target = "(internal)".to_string();
        }

        self.target = target;
        self.flow.reset();
        cx.notify();
    }

    pub fn apply_failed(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.flow.apply_failed(msg);
        cx.notify();
    }

    pub fn mode(&self) -> &'static str {
        self.flow.mode()
    }

    /// Collect uncommitted field edits for Ctrl+S / Save to commit before writing.
    pub fn pending_ops(&self, cx: &App) -> Vec<InspectorOp> {
        let Some(info) = self.target.as_ref() else {
            return Vec::new();
        };
        let mut ops = Vec::new();
        let name = self.name_input.read(cx).value().trim().to_string();
        if info.editable_name && name != info.name {
            ops.push(InspectorOp::RenameName { new_name: name });
        }
        match info.tag.as_str() {
            "state" => {
                let prologue = self.prologue_input.read(cx).value().to_string();
                if prologue != info.prologue {
                    ops.push(InspectorOp::SyncStateBlock {
                        kind: "prologue".to_string(),
                        content: prologue,
                    });
                }
                let entry = self.entry_input.read(cx).value().to_string();
                if entry != info.entry {
                    ops.push(InspectorOp::SyncStateBlock {
                        kind: "entry".to_string(),
                        content: entry,
                    });
                }
                let exit = self.exit_input.read(cx).value().to_string();
                if exit != info.exit {
                    ops.push(InspectorOp::SyncStateBlock {
                        kind: "exit".to_string(),
                        content: exit,
                    });
                }
            }
            "entry" => {
                let entry = self.entry_input.read(cx).value().to_string();
                if entry != info.entry {
                    ops.push(InspectorOp::SyncStateBlock {
                        kind: "entry".to_string(),
                        content: entry,
                    });
                }
            }
            "exit" => {
                let exit = self.exit_input.read(cx).value().to_string();
                if exit != info.exit {
                    ops.push(InspectorOp::SyncStateBlock {
                        kind: "exit".to_string(),
                        content: exit,
                    });
                }
            }
            "tran" => {
                let trig = self.trig_input.read(cx).value().trim().to_string();
                if trig != info.trig {
                    ops.push(InspectorOp::SetTrig { trig });
                }
                let action = self.action_input.read(cx).value().to_string();
                if action != info.action {
                    ops.push(InspectorOp::SyncAction { content: action });
                }
            }
            "choice" | "else" => {
                if info.tag == "choice" {
                    let guard = self.guard_input.read(cx).value().to_string();
                    if guard != info.guard {
                        ops.push(InspectorOp::SetGuard { guard });
                    }
                }
                let action = self.action_input.read(cx).value().to_string();
                if action != info.action {
                    ops.push(InspectorOp::SyncAction { content: action });
                }
            }
            "initial" | "history" => {
                let action = self.action_input.read(cx).value().to_string();
                if action != info.action {
                    ops.push(InspectorOp::SyncAction { content: action });
                }
            }
            "attribute" => {
                let value = self.type_input.read(cx).value().trim().to_string();
                if value != info.type_name {
                    ops.push(InspectorOp::SetType { value });
                }
            }
            "operation" => {
                let value = self.type_input.read(cx).value().trim().to_string();
                if value != info.type_name {
                    ops.push(InspectorOp::SetType { value });
                }
                let code = self.op_code_input.read(cx).value().to_string();
                if code != info.op_code {
                    ops.push(InspectorOp::SyncOpCode { content: code });
                }
            }
            "umodel" => {
                let new_name = self.name_input.read(cx).value().trim().to_string();
                if new_name != info.name {
                    ops.push(InspectorOp::UmodelRename { new_name });
                }
                let note = self.action_input.read(cx).value().to_string();
                if note != info.action {
                    ops.push(InspectorOp::UmodelSetNote { note });
                }
            }
            "umodel_attr" | "umodel_op" => {
                let new_name = self.name_input.read(cx).value().trim().to_string();
                if new_name != info.name {
                    ops.push(InspectorOp::UmodelRename { new_name });
                }
                let value = self.type_input.read(cx).value().trim().to_string();
                if value != info.type_name {
                    ops.push(InspectorOp::UmodelSetMemberType { type_name: value });
                }
            }
            "umodel_rel" => {
                let label = self.trig_input.read(cx).value().trim().to_string();
                if label != info.trig {
                    ops.push(InspectorOp::UmodelSetRelLabel { label });
                }
                let note = self.action_input.read(cx).value().to_string();
                if note != info.action {
                    ops.push(InspectorOp::UmodelSetRelNote { note });
                }
            }
            "statechart" => {
                let raw = self.evt_input.read(cx).value().trim().to_string();
                let evt = if raw.is_empty() { None } else { Some(raw) };
                let current = if info.evt_type.is_empty() {
                    None
                } else {
                    Some(info.evt_type.clone())
                };
                if evt != current {
                    ops.push(InspectorOp::SetEvt { evt });
                }
            }
            _ => {}
        }
        ops
    }

    fn render_top_actions(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Option<Div> {
        let mut row = h_flex().gap_1();
        match info.tag.as_str() {
            "state" => {
                row = row
                    .child(
                        Button::new("insp-state-up")
                            .label("Move up")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveState { dir: -1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-state-down")
                            .label("Move down")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveState { dir: 1 }));
                            })),
                    );
            }
            "tran" => {
                row = row
                    .child(
                        Button::new("insp-tran-up")
                            .label("Move up")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveTran { dir: -1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-tran-down")
                            .label("Move down")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveTran { dir: 1 }));
                            })),
                    );
            }
            "choice" | "else" => {
                row = row
                    .child(
                        Button::new("insp-branch-up")
                            .label("Move up")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveBranch { dir: -1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-branch-down")
                            .label("Move down")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveBranch { dir: 1 }));
                            })),
                    );
            }
            "class" => {
                if info.has_statechart {
                    return None;
                }
                row = row.child(
                    Button::new("insp-class-add-sm")
                        .label("Add SM")
                        .with_size(Size::Small)
                        .primary()
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::AddStatechart));
                        })),
                );
            }
            "statechart" => {
                row = row.child(
                    Button::new("insp-sm-delete")
                        .label("Delete SM")
                        .danger()
                        .with_size(Size::Small)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::DeleteMember));
                        })),
                );
            }
            "umodel" | "umodel_attr" | "umodel_op" => {
                row = row
                    .child(
                        Button::new("insp-uml-up")
                            .label("Move up")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::UmodelMove { dir: -1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-uml-down")
                            .label("Move down")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::UmodelMove { dir: 1 }));
                            })),
                    );
            }
            "umodel_rel" => {
                row = row
                    .child(
                        Button::new("insp-uml-dep-up")
                            .label("Move up")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::UmodelMoveRel { dir: -1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-uml-dep-down")
                            .label("Move down")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::UmodelMoveRel { dir: 1 }));
                            })),
                    );
            }
            "attribute" => {
                row = row
                    .child(
                        Button::new("insp-attr-up")
                            .label("Move up")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveAttribute { dir: -1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-attr-down")
                            .label("Move down")
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::MoveAttribute { dir: 1 }));
                            })),
                    )
                    .child(
                        Button::new("insp-attr-delete")
                            .label("Delete attribute")
                            .danger()
                            .with_size(Size::Small)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(InspectorEvent::Op(InspectorOp::DeleteMember));
                            })),
                    );
            }
            "operation" => {
                row = row.child(
                    Button::new("insp-op-delete")
                        .label("Delete operation")
                        .danger()
                        .with_size(Size::Small)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::DeleteMember));
                        })),
                );
            }
            _ => return None,
        }
        Some(row)
    }

    fn render_state(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Name"));
        col = col.child(Input::new(&self.name_input).w_full().with_size(Size::Small));
        col = col.child(lbl("Super state"));
        col = col.child(
            Select::new(&self.super_select)
                .w_full()
                .with_size(Size::Small)
                .placeholder("(top-level)"),
        );
        col = col.child(lbl("Prologue"));
        col = col.child(
            Textarea::new(&self.prologue_input)
                .w_full()
                .h(px(64.0))
                .with_size(Size::Small),
        );
        for (input, label) in [(&self.entry_input, "Entry"), (&self.exit_input, "Exit")] {
            col = col.child(lbl(label));
            col = col.child(
                Textarea::new(input)
                    .w_full()
                    .h(px(72.0))
                    .with_size(Size::Small),
            );
        }
        col = col.child(lbl("History"));
        let mut hrow = h_flex().gap_1();
        if info.history_type.is_empty() {
            hrow = hrow
                .child(
                    Button::new("insp-hist-shallow")
                        .label("Add shallow")
                        .with_size(Size::Small)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::SetHistory {
                                history_type: Some("shallow".to_string()),
                            }));
                        })),
                )
                .child(
                    Button::new("insp-hist-deep")
                        .label("Add deep")
                        .with_size(Size::Small)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::SetHistory {
                                history_type: Some("deep".to_string()),
                            }));
                        })),
                );
        } else {
            hrow = hrow
                .child(
                    Button::new("insp-hist-shallow")
                        .label("shallow")
                        .with_size(Size::Small)
                        .when(info.history_type == "shallow", |b| b.primary())
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::SetHistory {
                                history_type: Some("shallow".to_string()),
                            }));
                        })),
                )
                .child(
                    Button::new("insp-hist-deep")
                        .label("deep")
                        .with_size(Size::Small)
                        .when(info.history_type == "deep", |b| b.primary())
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::SetHistory {
                                history_type: Some("deep".to_string()),
                            }));
                        })),
                );
        }
        col = col.child(hrow);

        col = col.child(lbl(if info.has_initial {
            "Initial target"
        } else {
            "Add initial transition"
        }));
        if info.initial_targets.is_empty() {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Add a child state first."),
            );
        } else {
            col = col.child(
                Select::new(&self.target_select)
                    .w_full()
                    .with_size(Size::Small)
                    .placeholder(if info.has_initial {
                        "(select initial target)"
                    } else {
                        "(select target to add)"
                    }),
            );
        }

        col = col.child(lbl("Add transition"));
        col = col.child(
            Input::new(&self.new_trig_input)
                .w_full()
                .with_size(Size::Small),
        );
        col = col.child(
            Select::new(&self.new_target_select)
                .w_full()
                .with_size(Size::Small),
        );
        col = col.child(
            Button::new("insp-add-tran")
                .label("Add transition")
                .with_size(Size::Small)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let trig = this.new_trig_input.read(cx).value().trim().to_string();
                    let target = parse_target_option(&this.new_tran_target).0;
                    cx.emit(InspectorEvent::Op(InspectorOp::AddTran { trig, target }));
                })),
        );

        col = col.child(lbl("Add child state"));
        col = col.child(
            Input::new(&self.new_state_input)
                .w_full()
                .with_size(Size::Small),
        );
        col = col.child(
            Button::new("insp-add-child-state")
                .label("Add child state")
                .with_size(Size::Small)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let name = this.new_state_input.read(cx).value().trim().to_string();
                    cx.emit(InspectorEvent::Op(InspectorOp::AddChildState { name }));
                })),
        );
        col
    }

    fn render_branch_adder(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        if !info.target.is_empty() {
            return col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Set Target to (internal) before adding choice segments."),
            );
        }
        let add_choice_label = if info.child_has_choice {
            "Add else if"
        } else {
            "Add if"
        };
        col = col.child(lbl("New guard"));
        col = col.child(
            Textarea::new(&self.new_guard_input)
                .w_full()
                .h(px(56.0))
                .with_size(Size::Small),
        );
        let mut row = h_flex().gap_2().child(
            Button::new("insp-add-choice")
                .label(add_choice_label)
                .with_size(Size::Small)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let guard = this.new_guard_input.read(cx).value().to_string();
                    cx.emit(InspectorEvent::Op(InspectorOp::AddBranch {
                        guard: Some(guard),
                    }));
                })),
        );
        if !info.child_has_else {
            row = row.child(
                Button::new("insp-add-else")
                    .label("Add else")
                    .with_size(Size::Small)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(InspectorEvent::Op(InspectorOp::AddBranch { guard: None }));
                    })),
            );
        }
        col.child(row)
    }

    fn render_tran(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Trigger"));
        col = col.child(Input::new(&self.trig_input).w_full().with_size(Size::Small));
        if info.has_choices {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Target is chosen on each choice segment."),
            );
        } else {
            col = col.child(lbl("Target"));
            col = col.child(
                Select::new(&self.target_select)
                    .w_full()
                    .with_size(Size::Small),
            );
        }
        col = col.child(lbl("Action"));
        col = col.child(
            Textarea::new(&self.action_input)
                .w_full()
                .h(px(84.0))
                .with_size(Size::Small),
        );
        col = col.child(self.render_branch_adder(info, cx));
        col
    }

    fn render_branch(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!("segment: {}", info.branch_role)),
        );
        if info.tag == "choice" {
            col = col.child(lbl("Guard"));
            col = col.child(
                Textarea::new(&self.guard_input)
                    .w_full()
                    .h(px(64.0))
                    .with_size(Size::Small),
            );
        }
        col = col.child(lbl("Action"));
        col = col.child(
            Textarea::new(&self.action_input)
                .w_full()
                .h(px(84.0))
                .with_size(Size::Small),
        );
        if info.has_choices {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Target is chosen on nested segments."),
            );
        } else {
            col = col.child(lbl("Target"));
            col = col.child(
                Select::new(&self.target_select)
                    .w_full()
                    .with_size(Size::Small),
            );
        }
        col = col.child(self.render_branch_adder(info, cx));
        col
    }

    fn render_action_only(&self) -> Div {
        v_flex().w_full().gap_1().child(lbl("Action")).child(
            Textarea::new(&self.action_input)
                .w_full()
                .h(px(84.0))
                .with_size(Size::Small),
        )
    }

    fn render_initial(&self) -> Div {
        v_flex()
            .w_full()
            .gap_1()
            .child(lbl("Target"))
            .child(
                Select::new(&self.target_select)
                    .w_full()
                    .with_size(Size::Small),
            )
            .child(self.render_action_only())
    }

    fn render_history(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Type"));
        col = col.child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("insp-hist-row-shallow")
                        .label("shallow")
                        .with_size(Size::Small)
                        .when(info.history_type != "deep", |b| b.primary())
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::SetType {
                                value: "shallow".to_string(),
                            }));
                        })),
                )
                .child(
                    Button::new("insp-hist-row-deep")
                        .label("deep")
                        .with_size(Size::Small)
                        .when(info.history_type == "deep", |b| b.primary())
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::SetType {
                                value: "deep".to_string(),
                            }));
                        })),
                ),
        );
        col = col.child(lbl("Default target"));
        col = col.child(
            Select::new(&self.target_select)
                .w_full()
                .with_size(Size::Small),
        );
        col.child(self.render_action_only())
    }

    fn render_entry_exit(&self, info: &SelectionInfo) -> Div {
        let input = if info.tag == "entry" {
            &self.entry_input
        } else {
            &self.exit_input
        };
        v_flex().w_full().gap_1().child(lbl("Action code")).child(
            Textarea::new(input)
                .w_full()
                .h(px(96.0))
                .with_size(Size::Small),
        )
    }

    fn render_attr_op(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Name"));
        col = col.child(Input::new(&self.name_input).w_full().with_size(Size::Small));
        col = col.child(lbl("Type"));
        col = col.child(Input::new(&self.type_input).w_full().with_size(Size::Small));
        if info.tag == "operation" {
            col = col.child(lbl("Code"));
            col = col.child(
                Textarea::new(&self.op_code_input)
                    .w_full()
                    .h(px(160.0))
                    .with_size(Size::Small),
            );
        }
        let _ = cx;
        col
    }

    fn render_statechart(&self) -> Div {
        v_flex()
            .w_full()
            .gap_1()
            .child(lbl("Event type (evt)"))
            .child(Input::new(&self.evt_input).w_full().with_size(Size::Small))
    }

    fn render_umodel(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Kind"));
        for pair in [["package", "subsystem"], ["component", "interface"]] {
            let mut row = h_flex().gap_1();
            for kind in pair {
                row = row.child(
                    Button::new(format!("uml-kind-{}", kind))
                        .label(kind)
                        .with_size(Size::Small)
                        .when(info.type_name == kind, |b| b.primary())
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::UmodelSetKind {
                                kind: kind.to_string(),
                            }));
                        })),
                );
            }
            col = col.child(row);
        }
        if info.type_name == "interface" {
            col = col.child(lbl("Role"));
            let current = if info.umodel_role.is_empty() {
                "provides"
            } else {
                info.umodel_role.as_str()
            };
            let mut row = h_flex().gap_1();
            for role in ["provides", "requires"] {
                row = row.child(
                    Button::new(format!("uml-interface-role-{}", role))
                        .label(role)
                        .with_size(Size::Small)
                        .when(current == role, |b| b.primary())
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(InspectorEvent::Op(InspectorOp::UmodelSetInterfaceRole {
                                role: role.to_string(),
                            }));
                        })),
                );
            }
            col = col.child(row);
        }
        col = col.child(lbl("Name"));
        col = col.child(Input::new(&self.name_input).w_full().with_size(Size::Small));
        col = col.child(lbl("Note"));
        col = col.child(
            Textarea::new(&self.action_input)
                .w_full()
                .h(px(140.0))
                .with_size(Size::Small),
        );
        col
    }

    fn render_umodel_rel(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Kind"));
        let mut krow = h_flex().gap_1();
        for kind in ["dependency", "realize"] {
            krow = krow.child(
                Button::new(format!("uml-rel-kind-{}", kind))
                    .label(kind)
                    .with_size(Size::Small)
                    .when(info.type_name == kind, |b| b.primary())
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(InspectorEvent::Op(InspectorOp::UmodelSetRelKind {
                            kind: kind.to_string(),
                        }));
                    })),
            );
        }
        col = col.child(krow);
        col = col.child(lbl("From"));
        col = col.child(div().text_sm().child(info.super_name.clone()));
        col = col.child(lbl("To"));
        col = col.child(div().text_sm().child(info.target.clone()));
        col = col.child(lbl("Label"));
        col = col.child(Input::new(&self.trig_input).w_full().with_size(Size::Small));
        col = col.child(lbl("Note"));
        col = col.child(
            Textarea::new(&self.action_input)
                .w_full()
                .h(px(120.0))
                .with_size(Size::Small),
        );
        col
    }

    fn render_umodel_member(
        &self,
        _info: &SelectionInfo,
        cx: &mut Context<Self>,
        is_op: bool,
    ) -> Div {
        let _ = cx;
        let mut col = v_flex().w_full().gap_1();
        col = col.child(lbl("Kind"));
        col = col.child(
            div()
                .text_sm()
                .child(if is_op { "operation" } else { "attribute" }),
        );
        col = col.child(lbl("Name"));
        col = col.child(Input::new(&self.name_input).w_full().with_size(Size::Small));
        col = col.child(lbl("Type"));
        col = col.child(Input::new(&self.type_input).w_full().with_size(Size::Small));
        col
    }

    fn render_named(&self, info: &SelectionInfo, cx: &mut Context<Self>) -> Div {
        let _ = (info, cx);
        v_flex()
            .w_full()
            .gap_1()
            .child(lbl("Name"))
            .child(Input::new(&self.name_input).w_full().with_size(Size::Small))
    }
}

impl Render for InspectorPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut col = v_flex()
            .id("inspector-scroll")
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap_2()
            .p_2()
            .overflow_y_scroll();
        let Some(info) = self.target.clone() else {
            return v_flex()
                .id("inspector-pane")
                .size_full()
                .w_full()
                .bg(cx.theme().background)
                .child(
                    col.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Select a node in the diagram."),
                    ),
                )
                .child(
                    div()
                        .w_full()
                        .flex_none()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("INSPECTOR"),
                );
        };

        col = col.child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .child(info.title.clone()),
        );
        if let Some(actions) = self.render_top_actions(&info, cx) {
            col = col.child(actions);
        }
        if !matches!(
            info.tag.as_str(),
            "umodel" | "umodel_rel" | "umodel_attr" | "umodel_op"
        ) {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Enter commits inputs · Ctrl+Enter commits code · empty code deletes block",
                    ),
            );
        }

        let body: AnyElement = match info.tag.as_str() {
            "state" => self.render_state(&info, cx).into_any_element(),
            "tran" => self.render_tran(&info, cx).into_any_element(),
            "choice" | "else" => self.render_branch(&info, cx).into_any_element(),
            "initial" => self.render_initial().into_any_element(),
            "history" => self.render_history(&info, cx).into_any_element(),
            "entry" | "exit" => self.render_entry_exit(&info).into_any_element(),
            "attribute" | "operation" => self.render_attr_op(&info, cx).into_any_element(),
            "statechart" => self.render_statechart().into_any_element(),
            "class" | "package" => self.render_named(&info, cx).into_any_element(),
            "umodel" => self.render_umodel(&info, cx).into_any_element(),
            "umodel_rel" => self.render_umodel_rel(&info, cx).into_any_element(),
            "umodel_attr" => self
                .render_umodel_member(&info, cx, false)
                .into_any_element(),
            "umodel_op" => self
                .render_umodel_member(&info, cx, true)
                .into_any_element(),
            _ => div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("This element is read-only in the HSM inspector.")
                .into_any_element(),
        };
        col = col.child(body);

        if !matches!(
            info.tag.as_str(),
            "umodel" | "umodel_rel" | "umodel_attr" | "umodel_op"
        ) {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("edit session: {}", self.flow.mode())),
            );
        }
        if !self.flow.error_text().is_empty() {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(self.flow.error_text().to_string()),
            );
        }
        v_flex()
            .id("inspector-pane")
            .size_full()
            .w_full()
            .bg(cx.theme().background)
            .child(col)
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .px_2()
                    .py_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("INSPECTOR"),
            )
    }
}
