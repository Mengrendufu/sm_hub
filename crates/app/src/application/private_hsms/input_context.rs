#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, unused_variables, dead_code)]

use rs_hsm_::{Hsm, HsmStateRet, HsmTrait, SM_HSM_TOP, SM_State, StateRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputPhase {
    Normal,
    PopupOpen,
    DropdownOpen,
    Modal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEffect {
    Save,
    Undo,
    Redo,
    ClearSelection,
    CloseOverlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputContextEvt {
    SAVE_SIG,
    UNDO_SIG,
    REDO_SIG,
    ESCAPE_SIG,
    POPUP_OPEN_SIG,
    DROPDOWN_OPEN_SIG,
    MODAL_OPEN_SIG,
    DISMISS_SIG,
}

// vvvvvvvvvvvvvvvv $declare_ao${PrivateHsm::InputContextCtx} vvvvvvvvvvvvvvvv
pub struct InputContextCtx {
    phase: InputPhase,
    effects: Vec<InputEffect>,
}
// ^^^^^^^^^^^^^^^^ $declare_ao${PrivateHsm::InputContextCtx} ^^^^^^^^^^^^^^^^

// vvvvvvvvvvvvvvvv $define_sm${PrivateHsm::InputContextCtx} vvvvvvvvvvvvvvvvv
impl HsmTrait for InputContextCtx {
    type Event = InputContextEvt;

    fn top_initial(me: &mut Self) -> StateRef<Self> {
        &InputContextCtx_active
    }
}

static InputContextCtx_active: SM_State<InputContextCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: Some(InputContextCtx_active_init_),
    entry: None,
    exit: None,
    handler: InputContextCtx_active_,
};

static InputContextCtx_normal: SM_State<InputContextCtx> = SM_State {
    parent: Some(&InputContextCtx_active),
    init: None,
    entry: Some(InputContextCtx_normal_entry_),
    exit: None,
    handler: InputContextCtx_normal_,
};

static InputContextCtx_popup: SM_State<InputContextCtx> = SM_State {
    parent: Some(&InputContextCtx_active),
    init: None,
    entry: Some(InputContextCtx_popup_entry_),
    exit: None,
    handler: InputContextCtx_popup_,
};

static InputContextCtx_dropdown: SM_State<InputContextCtx> = SM_State {
    parent: Some(&InputContextCtx_active),
    init: None,
    entry: Some(InputContextCtx_dropdown_entry_),
    exit: None,
    handler: InputContextCtx_dropdown_,
};

static InputContextCtx_modal: SM_State<InputContextCtx> = SM_State {
    parent: Some(&InputContextCtx_active),
    init: None,
    entry: Some(InputContextCtx_modal_entry_),
    exit: None,
    handler: InputContextCtx_modal_,
};

fn InputContextCtx_active_init_(me: &mut InputContextCtx) -> StateRef<InputContextCtx> {
    &InputContextCtx_normal
}

fn InputContextCtx_active_(me: &mut InputContextCtx, event: &InputContextEvt) -> HsmStateRet<InputContextCtx> {
    match event {
        InputContextEvt::SAVE_SIG => {
            me.effects.push(InputEffect::Save);
            HsmStateRet::SM_HANDLED
        }
        InputContextEvt::UNDO_SIG => {
            me.effects.push(InputEffect::Undo);
            HsmStateRet::SM_HANDLED
        }
        InputContextEvt::REDO_SIG => {
            me.effects.push(InputEffect::Redo);
            HsmStateRet::SM_HANDLED
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InputContextCtx_normal_entry_(me: &mut InputContextCtx) {
    me.phase = InputPhase::Normal;
}

fn InputContextCtx_normal_(me: &mut InputContextCtx, event: &InputContextEvt) -> HsmStateRet<InputContextCtx> {
    match event {
        InputContextEvt::ESCAPE_SIG => {
            me.effects.push(InputEffect::ClearSelection);
            HsmStateRet::SM_HANDLED
        }
        InputContextEvt::POPUP_OPEN_SIG => {
            HsmStateRet::SM_TRANSITION(&InputContextCtx_popup)
        }
        InputContextEvt::DROPDOWN_OPEN_SIG => {
            HsmStateRet::SM_TRANSITION(&InputContextCtx_dropdown)
        }
        InputContextEvt::MODAL_OPEN_SIG => {
            HsmStateRet::SM_TRANSITION(&InputContextCtx_modal)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InputContextCtx_popup_entry_(me: &mut InputContextCtx) {
    me.phase = InputPhase::PopupOpen;
}

fn InputContextCtx_popup_(me: &mut InputContextCtx, event: &InputContextEvt) -> HsmStateRet<InputContextCtx> {
    match event {
        InputContextEvt::ESCAPE_SIG => {
            me.effects.push(InputEffect::CloseOverlay);
            HsmStateRet::SM_TRANSITION(&InputContextCtx_normal)
        }
        InputContextEvt::DISMISS_SIG => {
            HsmStateRet::SM_TRANSITION(&InputContextCtx_normal)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InputContextCtx_dropdown_entry_(me: &mut InputContextCtx) {
    me.phase = InputPhase::DropdownOpen;
}

fn InputContextCtx_dropdown_(me: &mut InputContextCtx, event: &InputContextEvt) -> HsmStateRet<InputContextCtx> {
    match event {
        InputContextEvt::ESCAPE_SIG => {
            me.effects.push(InputEffect::CloseOverlay);
            HsmStateRet::SM_TRANSITION(&InputContextCtx_normal)
        }
        InputContextEvt::DISMISS_SIG => {
            HsmStateRet::SM_TRANSITION(&InputContextCtx_normal)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InputContextCtx_modal_entry_(me: &mut InputContextCtx) {
    me.phase = InputPhase::Modal;
}

fn InputContextCtx_modal_(me: &mut InputContextCtx, event: &InputContextEvt) -> HsmStateRet<InputContextCtx> {
    match event {
        InputContextEvt::SAVE_SIG => {
            HsmStateRet::SM_HANDLED
        }
        InputContextEvt::UNDO_SIG => {
            HsmStateRet::SM_HANDLED
        }
        InputContextEvt::REDO_SIG => {
            HsmStateRet::SM_HANDLED
        }
        InputContextEvt::ESCAPE_SIG => {
            me.effects.push(InputEffect::CloseOverlay);
            HsmStateRet::SM_TRANSITION(&InputContextCtx_normal)
        }
        InputContextEvt::DISMISS_SIG => {
            HsmStateRet::SM_TRANSITION(&InputContextCtx_normal)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}
// ^^^^^^^^^^^^^^^^ $define_sm${PrivateHsm::InputContextCtx} ^^^^^^^^^^^^^^^^^

pub struct InputContextHsm {
    hsm: Hsm<InputContextCtx>,
    ctx: InputContextCtx,
}

impl InputContextHsm {
    pub fn new() -> Self {
        let mut ctx = InputContextCtx {
            phase: InputPhase::Normal,
            effects: Vec::new(),
        };
        let hsm = Hsm::<InputContextCtx>::init(&mut ctx);
        Self { hsm, ctx }
    }

    pub fn dispatch(&mut self, evt: &InputContextEvt) -> Vec<InputEffect> {
        self.hsm.dispatch(&mut self.ctx, evt);
        std::mem::take(&mut self.ctx.effects)
    }

    pub fn phase(&self) -> InputPhase {
        self.ctx.phase
    }
}