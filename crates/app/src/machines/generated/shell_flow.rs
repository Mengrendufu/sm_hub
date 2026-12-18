#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, unused_variables)]

use rs_hsm_::{Hsm, HsmStateRet, HsmTrait, SM_HSM_TOP, SM_State, StateRef};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEvt {
    NEW_MODEL_SIG,
    OPEN_MODEL_SIG,
    DOCUMENT_OPENED_SIG,
    SAVE_SIG,
    SAVE_AS_SIG,
    SAVE_AS_DONE_SIG,
    SAVED_SIG,
    EDIT_SIG,
    GENERATE_SIG,
    CLOSE_DOCUMENT_SIG,
    DISCARD_DOCUMENT_SIG,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEffect {
    ShowNewDialog,
    ShowOpenDialog,
    ShowSaveAsDialog,
    ShowDiscardConfirm,
    SaveDocument,
    Generate,
}

pub struct ShellFlowCtx {
    dirty: bool,
    effects: Vec<ShellEffect>,
    has_document: bool,
}

pub struct ShellFlow {
    hsm: Hsm<ShellFlowCtx>,
    ctx: ShellFlowCtx,
}

impl ShellFlow {
    pub fn new() -> Self {
        let mut ctx = ShellFlowCtx {
            has_document: false,
            dirty: false,
            effects: Vec::new(),
        };
        let hsm = Hsm::<ShellFlowCtx>::init(&mut ctx);
        Self { hsm, ctx }
    }

    pub fn dispatch(&mut self, event: &ShellEvt) -> Vec<ShellEffect> {
        self.hsm.dispatch(&mut self.ctx, event);
        std::mem::take(&mut self.ctx.effects)
    }

    pub fn has_document(&self) -> bool {
        self.ctx.has_document
    }

    pub fn dirty(&self) -> bool {
        self.ctx.dirty
    }
}

impl HsmTrait for ShellFlowCtx {
    type Event = ShellEvt;

    fn top_initial(me: &mut Self) -> StateRef<Self> {
        &ShellFlowCtx_no_document
    }
}

static ShellFlowCtx_no_document: SM_State<ShellFlowCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: None,
    exit: None,
    handler: ShellFlowCtx_no_document_,
};

static ShellFlowCtx_document_open: SM_State<ShellFlowCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: Some(ShellFlowCtx_document_open_init_),
    entry: None,
    exit: None,
    handler: ShellFlowCtx_document_open_,
};

static ShellFlowCtx_clean: SM_State<ShellFlowCtx> = SM_State {
    parent: Some(&ShellFlowCtx_document_open),
    init: None,
    entry: None,
    exit: None,
    handler: ShellFlowCtx_clean_,
};

static ShellFlowCtx_dirty: SM_State<ShellFlowCtx> = SM_State {
    parent: Some(&ShellFlowCtx_document_open),
    init: None,
    entry: None,
    exit: None,
    handler: ShellFlowCtx_dirty_,
};

fn ShellFlowCtx_no_document_(me: &mut ShellFlowCtx, event: &ShellEvt) -> HsmStateRet<ShellFlowCtx> {
    match event {
        ShellEvt::NEW_MODEL_SIG => {
            me.effects.push(ShellEffect::ShowNewDialog);
            HsmStateRet::SM_HANDLED
        }
        ShellEvt::OPEN_MODEL_SIG => {
            me.effects.push(ShellEffect::ShowOpenDialog);
            HsmStateRet::SM_HANDLED
        }
        ShellEvt::DOCUMENT_OPENED_SIG => {
            me.has_document = true;
            me.dirty = false;
            HsmStateRet::SM_TRANSITION(&ShellFlowCtx_document_open)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn ShellFlowCtx_document_open_init_(me: &mut ShellFlowCtx) -> StateRef<ShellFlowCtx> {
    &ShellFlowCtx_clean
}

fn ShellFlowCtx_document_open_(me: &mut ShellFlowCtx, event: &ShellEvt) -> HsmStateRet<ShellFlowCtx> {
    match event {
        ShellEvt::OPEN_MODEL_SIG => {
            me.effects.push(ShellEffect::ShowOpenDialog);
            HsmStateRet::SM_HANDLED
        }
        ShellEvt::SAVE_SIG => {
            me.effects.push(ShellEffect::SaveDocument);
            HsmStateRet::SM_HANDLED
        }
        ShellEvt::SAVE_AS_SIG => {
            me.effects.push(ShellEffect::ShowSaveAsDialog);
            HsmStateRet::SM_HANDLED
        }
        ShellEvt::GENERATE_SIG => {
            me.effects.push(ShellEffect::Generate);
            HsmStateRet::SM_HANDLED
        }
        ShellEvt::SAVED_SIG => {
            me.dirty = false;
            HsmStateRet::SM_TRANSITION(&ShellFlowCtx_clean)
        }
        ShellEvt::SAVE_AS_DONE_SIG => {
            me.dirty = false;
            HsmStateRet::SM_TRANSITION(&ShellFlowCtx_clean)
        }
        ShellEvt::DOCUMENT_OPENED_SIG => {
            me.has_document = true;
            me.dirty = false;
            HsmStateRet::SM_TRANSITION(&ShellFlowCtx_clean)
        }
        ShellEvt::CLOSE_DOCUMENT_SIG => {
            if !me.dirty {
                me.has_document = false;
                return HsmStateRet::SM_TRANSITION(&ShellFlowCtx_no_document);
            } else {
                me.effects.push(ShellEffect::ShowDiscardConfirm);
                return HsmStateRet::SM_HANDLED;
            }
        }
        ShellEvt::DISCARD_DOCUMENT_SIG => {
            me.has_document = false;
            me.dirty = false;
            HsmStateRet::SM_TRANSITION(&ShellFlowCtx_no_document)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn ShellFlowCtx_clean_(me: &mut ShellFlowCtx, event: &ShellEvt) -> HsmStateRet<ShellFlowCtx> {
    match event {
        ShellEvt::EDIT_SIG => {
            me.dirty = true;
            HsmStateRet::SM_TRANSITION(&ShellFlowCtx_dirty)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn ShellFlowCtx_dirty_(me: &mut ShellFlowCtx, event: &ShellEvt) -> HsmStateRet<ShellFlowCtx> {
    match event {
        ShellEvt::EDIT_SIG => {
            HsmStateRet::SM_HANDLED
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_save_edit_close_flow() {
        let mut flow = ShellFlow::new();
        assert!(!flow.has_document());
        assert!(!flow.dirty());

        assert_eq!(flow.dispatch(&ShellEvt::NEW_MODEL_SIG), vec![ShellEffect::ShowNewDialog]);
        assert_eq!(flow.dispatch(&ShellEvt::DOCUMENT_OPENED_SIG), vec![]);
        assert!(flow.has_document());
        assert!(!flow.dirty());

        assert_eq!(flow.dispatch(&ShellEvt::SAVE_SIG), vec![ShellEffect::SaveDocument]);
        assert_eq!(flow.dispatch(&ShellEvt::EDIT_SIG), vec![]);
        assert!(flow.dirty());
        assert_eq!(flow.dispatch(&ShellEvt::EDIT_SIG), vec![]);
        assert_eq!(flow.dispatch(&ShellEvt::SAVED_SIG), vec![]);
        assert!(!flow.dirty());

        assert_eq!(flow.dispatch(&ShellEvt::EDIT_SIG), vec![]);
        assert!(flow.dirty());
        assert_eq!(flow.dispatch(&ShellEvt::CLOSE_DOCUMENT_SIG), vec![ShellEffect::ShowDiscardConfirm]);
        assert!(flow.has_document());
        assert_eq!(flow.dispatch(&ShellEvt::DISCARD_DOCUMENT_SIG), vec![]);
        assert!(!flow.has_document());
        assert!(!flow.dirty());
    }

    #[test]
    fn clean_close_skips_confirm() {
        let mut flow = ShellFlow::new();
        flow.dispatch(&ShellEvt::DOCUMENT_OPENED_SIG);
        assert_eq!(flow.dispatch(&ShellEvt::CLOSE_DOCUMENT_SIG), vec![]);
        assert!(!flow.has_document());
    }

    #[test]
    fn no_document_ignores_document_events() {
        let mut flow = ShellFlow::new();
        assert_eq!(flow.dispatch(&ShellEvt::SAVE_SIG), vec![]);
        assert_eq!(flow.dispatch(&ShellEvt::CLOSE_DOCUMENT_SIG), vec![]);
        assert!(!flow.has_document());
    }
}