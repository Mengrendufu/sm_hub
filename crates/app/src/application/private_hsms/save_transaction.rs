#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, unused_variables, dead_code)]

use rs_hsm_::{Hsm, HsmStateRet, HsmTrait, SM_HSM_TOP, SM_State, StateRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavePhase {
    Idle,
    CheckingExternal,
    Writing,
    Finalizing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveEffect {
    CheckBaseline,
    WriteFile,
    CommitBaseline,
    Saved,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveTransactionEvt {
    START_SIG,
    BASELINE_OK_SIG,
    CONFLICT_SIG,
    WRITE_OK_SIG,
    WRITE_FAILED_SIG,
    COMMIT_OK_SIG,
    COMMIT_FAILED_SIG,
}

// vvvvvvvvvvvvvv $declare_ao${PrivateHsm::SaveTransactionCtx} vvvvvvvvvvvvvvv
pub struct SaveTransactionCtx {
    phase: SavePhase,
    effects: Vec<SaveEffect>,
}
// ^^^^^^^^^^^^^^ $declare_ao${PrivateHsm::SaveTransactionCtx} ^^^^^^^^^^^^^^^

// vvvvvvvvvvvvvvv $define_sm${PrivateHsm::SaveTransactionCtx} vvvvvvvvvvvvvvv
impl HsmTrait for SaveTransactionCtx {
    type Event = SaveTransactionEvt;

    fn top_initial(me: &mut Self) -> StateRef<Self> {
        &SaveTransactionCtx_idle
    }
}

static SaveTransactionCtx_idle: SM_State<SaveTransactionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(SaveTransactionCtx_idle_entry_),
    exit: None,
    handler: SaveTransactionCtx_idle_,
};

static SaveTransactionCtx_checking: SM_State<SaveTransactionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(SaveTransactionCtx_checking_entry_),
    exit: None,
    handler: SaveTransactionCtx_checking_,
};

static SaveTransactionCtx_writing: SM_State<SaveTransactionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(SaveTransactionCtx_writing_entry_),
    exit: None,
    handler: SaveTransactionCtx_writing_,
};

static SaveTransactionCtx_finalizing: SM_State<SaveTransactionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(SaveTransactionCtx_finalizing_entry_),
    exit: None,
    handler: SaveTransactionCtx_finalizing_,
};

fn SaveTransactionCtx_idle_entry_(me: &mut SaveTransactionCtx) {
    me.phase = SavePhase::Idle;
}

fn SaveTransactionCtx_idle_(me: &mut SaveTransactionCtx, event: &SaveTransactionEvt) -> HsmStateRet<SaveTransactionCtx> {
    match event {
        SaveTransactionEvt::START_SIG => {
            me.effects.push(SaveEffect::CheckBaseline);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_checking)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn SaveTransactionCtx_checking_entry_(me: &mut SaveTransactionCtx) {
    me.phase = SavePhase::CheckingExternal;
}

fn SaveTransactionCtx_checking_(me: &mut SaveTransactionCtx, event: &SaveTransactionEvt) -> HsmStateRet<SaveTransactionCtx> {
    match event {
        SaveTransactionEvt::BASELINE_OK_SIG => {
            me.effects.push(SaveEffect::WriteFile);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_writing)
        }
        SaveTransactionEvt::CONFLICT_SIG => {
            me.effects.push(SaveEffect::Fail);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_idle)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn SaveTransactionCtx_writing_entry_(me: &mut SaveTransactionCtx) {
    me.phase = SavePhase::Writing;
}

fn SaveTransactionCtx_writing_(me: &mut SaveTransactionCtx, event: &SaveTransactionEvt) -> HsmStateRet<SaveTransactionCtx> {
    match event {
        SaveTransactionEvt::WRITE_OK_SIG => {
            me.effects.push(SaveEffect::CommitBaseline);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_finalizing)
        }
        SaveTransactionEvt::WRITE_FAILED_SIG => {
            me.effects.push(SaveEffect::Fail);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_idle)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn SaveTransactionCtx_finalizing_entry_(me: &mut SaveTransactionCtx) {
    me.phase = SavePhase::Finalizing;
}

fn SaveTransactionCtx_finalizing_(me: &mut SaveTransactionCtx, event: &SaveTransactionEvt) -> HsmStateRet<SaveTransactionCtx> {
    match event {
        SaveTransactionEvt::COMMIT_OK_SIG => {
            me.effects.push(SaveEffect::Saved);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_idle)
        }
        SaveTransactionEvt::COMMIT_FAILED_SIG => {
            me.effects.push(SaveEffect::Fail);
            HsmStateRet::SM_TRANSITION(&SaveTransactionCtx_idle)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}
// ^^^^^^^^^^^^^^^ $define_sm${PrivateHsm::SaveTransactionCtx} ^^^^^^^^^^^^^^^

pub struct SaveTransactionHsm {
    hsm: Hsm<SaveTransactionCtx>,
    ctx: SaveTransactionCtx,
}

impl SaveTransactionHsm {
    pub fn new() -> Self {
        let mut ctx = SaveTransactionCtx {
            phase: SavePhase::Idle,
            effects: Vec::new(),
        };
        let hsm = Hsm::<SaveTransactionCtx>::init(&mut ctx);
        Self { hsm, ctx }
    }

    pub fn dispatch(&mut self, evt: &SaveTransactionEvt) -> Vec<SaveEffect> {
        self.hsm.dispatch(&mut self.ctx, evt);
        std::mem::take(&mut self.ctx.effects)
    }

    pub fn phase(&self) -> SavePhase {
        self.ctx.phase
    }
}