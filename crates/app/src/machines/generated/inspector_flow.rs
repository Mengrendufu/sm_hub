#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, unused_variables, dead_code)]

use rs_hsm_::{Hsm, HsmStateRet, HsmTrait, SM_HSM_TOP, SM_State, StateRef};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectorEvt {
    EDIT_SIG,
    RESET_SIG,
    APPLY_OK_SIG,
    APPLY_FAILED_SIG,
}

pub struct InspectorFlowCtx {
    mode: &'static str,
    draft_edited: bool,
    error_text: String,
}

pub struct InspectorFlow {
    hsm: Hsm<InspectorFlowCtx>,
    ctx: InspectorFlowCtx,
}

impl InspectorFlow {
    pub fn new() -> Self {
        let mut ctx = InspectorFlowCtx {
            mode: "idle",
            draft_edited: false,
            error_text: String::new(),
        };
        let hsm = Hsm::<InspectorFlowCtx>::init(&mut ctx);
        Self { hsm, ctx }
    }

    pub fn dispatch(&mut self, event: &InspectorEvt) {
        self.hsm.dispatch(&mut self.ctx, event);
    }

    pub fn edit(&mut self) {
        self.dispatch(&InspectorEvt::EDIT_SIG);
    }

    pub fn reset(&mut self) {
        self.dispatch(&InspectorEvt::RESET_SIG);
    }

    pub fn apply_ok(&mut self) {
        self.dispatch(&InspectorEvt::APPLY_OK_SIG);
    }

    pub fn apply_failed(&mut self, msg: impl Into<String>) {
        self.ctx.error_text = msg.into();
        self.dispatch(&InspectorEvt::APPLY_FAILED_SIG);
    }

    pub fn mode(&self) -> &'static str {
        self.ctx.mode
    }

    pub fn draft_edited(&self) -> bool {
        self.ctx.draft_edited
    }

    pub fn error_text(&self) -> &str {
        &self.ctx.error_text
    }
}

impl HsmTrait for InspectorFlowCtx {
    type Event = InspectorEvt;

    fn top_initial(me: &mut Self) -> StateRef<Self> {
        &InspectorFlowCtx_editing
    }
}

static InspectorFlowCtx_editing: SM_State<InspectorFlowCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: Some(InspectorFlowCtx_editing_init_),
    entry: None,
    exit: None,
    handler: InspectorFlowCtx_editing_,
};

static InspectorFlowCtx_idle: SM_State<InspectorFlowCtx> = SM_State {
    parent: Some(&InspectorFlowCtx_editing),
    init: None,
    entry: None,
    exit: None,
    handler: InspectorFlowCtx_idle_,
};

static InspectorFlowCtx_dirty: SM_State<InspectorFlowCtx> = SM_State {
    parent: Some(&InspectorFlowCtx_editing),
    init: None,
    entry: None,
    exit: None,
    handler: InspectorFlowCtx_dirty_,
};

static InspectorFlowCtx_error: SM_State<InspectorFlowCtx> = SM_State {
    parent: Some(&InspectorFlowCtx_editing),
    init: None,
    entry: None,
    exit: None,
    handler: InspectorFlowCtx_error_,
};

fn InspectorFlowCtx_editing_init_(me: &mut InspectorFlowCtx) -> StateRef<InspectorFlowCtx> {
    &InspectorFlowCtx_idle
}

fn InspectorFlowCtx_editing_(me: &mut InspectorFlowCtx, event: &InspectorEvt) -> HsmStateRet<InspectorFlowCtx> {
    match event {
        InspectorEvt::RESET_SIG => {
            me.mode = "idle";
            me.draft_edited = false;
            me.error_text.clear();
            HsmStateRet::SM_TRANSITION(&InspectorFlowCtx_idle)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InspectorFlowCtx_idle_(me: &mut InspectorFlowCtx, event: &InspectorEvt) -> HsmStateRet<InspectorFlowCtx> {
    match event {
        InspectorEvt::EDIT_SIG => {
            me.mode = "dirty";
            me.draft_edited = true;
            me.error_text.clear();
            HsmStateRet::SM_TRANSITION(&InspectorFlowCtx_dirty)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InspectorFlowCtx_dirty_(me: &mut InspectorFlowCtx, event: &InspectorEvt) -> HsmStateRet<InspectorFlowCtx> {
    match event {
        InspectorEvt::EDIT_SIG => {
            HsmStateRet::SM_HANDLED
        }
        InspectorEvt::APPLY_OK_SIG => {
            me.mode = "idle";
            me.draft_edited = false;
            me.error_text.clear();
            HsmStateRet::SM_TRANSITION(&InspectorFlowCtx_idle)
        }
        InspectorEvt::APPLY_FAILED_SIG => {
            me.mode = "error";
            HsmStateRet::SM_TRANSITION(&InspectorFlowCtx_error)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn InspectorFlowCtx_error_(me: &mut InspectorFlowCtx, event: &InspectorEvt) -> HsmStateRet<InspectorFlowCtx> {
    match event {
        InspectorEvt::EDIT_SIG => {
            me.mode = "dirty";
            me.draft_edited = true;
            me.error_text.clear();
            HsmStateRet::SM_TRANSITION(&InspectorFlowCtx_dirty)
        }
        InspectorEvt::APPLY_OK_SIG => {
            me.mode = "idle";
            me.draft_edited = false;
            me.error_text.clear();
            HsmStateRet::SM_TRANSITION(&InspectorFlowCtx_idle)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_error_recover_flow() {
        let mut flow = InspectorFlow::new();
        assert_eq!(flow.mode(), "idle");
        assert!(!flow.draft_edited());

        flow.edit();
        assert_eq!(flow.mode(), "dirty");
        assert!(flow.draft_edited());

        flow.apply_failed("name cannot be empty");
        assert_eq!(flow.mode(), "error");
        assert_eq!(flow.error_text(), "name cannot be empty");

        flow.edit();
        assert_eq!(flow.mode(), "dirty");
        assert_eq!(flow.error_text(), "");

        flow.apply_ok();
        assert_eq!(flow.mode(), "idle");
        assert!(!flow.draft_edited());
    }

    #[test]
    fn reset_returns_to_idle_from_dirty_and_error() {
        let mut flow = InspectorFlow::new();
        flow.edit();
        flow.reset();
        assert_eq!(flow.mode(), "idle");

        flow.edit();
        flow.apply_failed("bad");
        flow.apply_ok();
        assert_eq!(flow.mode(), "idle");
        assert_eq!(flow.error_text(), "");
        assert!(!flow.draft_edited());
    }
}