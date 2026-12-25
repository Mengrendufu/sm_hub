#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, unused_variables, dead_code)]

use rs_hsm_::{Hsm, HsmStateRet, HsmTrait, SM_HSM_TOP, SM_State, StateRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentPhase {
    Unloaded,
    Loading,
    Clean,
    Dirty,
    Conflict,
    Reloading,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentEffect {
    LoadModel,
    CreateModel,
    ClearDocument,
    ReloadModel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentLifecycleEvt {
    OPEN_SIG,
    NEW_SIG,
    CLOSE_SIG,
    LOAD_OK_SIG,
    LOAD_FAILED_SIG,
    EDIT_SIG,
    TEXT_CLEAN_SIG,
    SAVE_SUCCEEDED_SIG,
    EXTERNAL_CHANGED_SIG,
    EXTERNAL_CURRENT_SIG,
    RELOAD_DISCARD_SIG,
    RELOAD_OK_SIG,
    RELOAD_FAILED_SIG,
}

// vvvvvvvvvvvvv $declare_ao${PrivateHsm::DocumentLifecycleCtx} vvvvvvvvvvvvvv
pub struct DocumentLifecycleCtx {
    phase: DocumentPhase,
    effects: Vec<DocumentEffect>,
}
// ^^^^^^^^^^^^^ $declare_ao${PrivateHsm::DocumentLifecycleCtx} ^^^^^^^^^^^^^^

// vvvvvvvvvvvvvv $define_sm${PrivateHsm::DocumentLifecycleCtx} vvvvvvvvvvvvvv
impl HsmTrait for DocumentLifecycleCtx {
    type Event = DocumentLifecycleEvt;

    fn top_initial(me: &mut Self) -> StateRef<Self> {
        &DocumentLifecycleCtx_session
    }
}

static DocumentLifecycleCtx_session: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: Some(DocumentLifecycleCtx_session_init_),
    entry: None,
    exit: None,
    handler: DocumentLifecycleCtx_session_,
};

static DocumentLifecycleCtx_unloaded: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: Some(&DocumentLifecycleCtx_session),
    init: None,
    entry: Some(DocumentLifecycleCtx_unloaded_entry_),
    exit: None,
    handler: DocumentLifecycleCtx_unloaded_,
};

static DocumentLifecycleCtx_loading: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: Some(&DocumentLifecycleCtx_session),
    init: None,
    entry: Some(DocumentLifecycleCtx_loading_entry_),
    exit: None,
    handler: DocumentLifecycleCtx_loading_,
};

static DocumentLifecycleCtx_clean: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: Some(&DocumentLifecycleCtx_session),
    init: None,
    entry: Some(DocumentLifecycleCtx_clean_entry_),
    exit: None,
    handler: DocumentLifecycleCtx_clean_,
};

static DocumentLifecycleCtx_dirty: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: Some(&DocumentLifecycleCtx_session),
    init: None,
    entry: Some(DocumentLifecycleCtx_dirty_entry_),
    exit: None,
    handler: DocumentLifecycleCtx_dirty_,
};

static DocumentLifecycleCtx_conflict: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: Some(&DocumentLifecycleCtx_session),
    init: None,
    entry: Some(DocumentLifecycleCtx_conflict_entry_),
    exit: None,
    handler: DocumentLifecycleCtx_conflict_,
};

static DocumentLifecycleCtx_reloading: SM_State<DocumentLifecycleCtx> = SM_State {
    parent: Some(&DocumentLifecycleCtx_session),
    init: None,
    entry: Some(DocumentLifecycleCtx_reloading_entry_),
    exit: None,
    handler: DocumentLifecycleCtx_reloading_,
};

fn DocumentLifecycleCtx_session_init_(me: &mut DocumentLifecycleCtx) -> StateRef<DocumentLifecycleCtx> {
    &DocumentLifecycleCtx_unloaded
}

fn DocumentLifecycleCtx_session_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        DocumentLifecycleEvt::OPEN_SIG => {
            me.effects.push(DocumentEffect::LoadModel);
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_loading)
        }
        DocumentLifecycleEvt::NEW_SIG => {
            me.effects.push(DocumentEffect::CreateModel);
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_dirty)
        }
        DocumentLifecycleEvt::CLOSE_SIG => {
            me.effects.push(DocumentEffect::ClearDocument);
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_unloaded)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn DocumentLifecycleCtx_unloaded_entry_(me: &mut DocumentLifecycleCtx) {
    me.phase = DocumentPhase::Unloaded;
}

fn DocumentLifecycleCtx_unloaded_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        _ => HsmStateRet::SM_SUPER,
    }
}

fn DocumentLifecycleCtx_loading_entry_(me: &mut DocumentLifecycleCtx) {
    me.phase = DocumentPhase::Loading;
}

fn DocumentLifecycleCtx_loading_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        DocumentLifecycleEvt::LOAD_OK_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_clean)
        }
        DocumentLifecycleEvt::LOAD_FAILED_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_unloaded)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn DocumentLifecycleCtx_clean_entry_(me: &mut DocumentLifecycleCtx) {
    me.phase = DocumentPhase::Clean;
}

fn DocumentLifecycleCtx_clean_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        DocumentLifecycleEvt::EDIT_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_dirty)
        }
        DocumentLifecycleEvt::SAVE_SUCCEEDED_SIG => {
            HsmStateRet::SM_HANDLED
        }
        DocumentLifecycleEvt::EXTERNAL_CHANGED_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_reloading)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn DocumentLifecycleCtx_dirty_entry_(me: &mut DocumentLifecycleCtx) {
    me.phase = DocumentPhase::Dirty;
}

fn DocumentLifecycleCtx_dirty_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        DocumentLifecycleEvt::EDIT_SIG => {
            HsmStateRet::SM_HANDLED
        }
        DocumentLifecycleEvt::TEXT_CLEAN_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_clean)
        }
        DocumentLifecycleEvt::SAVE_SUCCEEDED_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_clean)
        }
        DocumentLifecycleEvt::EXTERNAL_CHANGED_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_conflict)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn DocumentLifecycleCtx_conflict_entry_(me: &mut DocumentLifecycleCtx) {
    me.phase = DocumentPhase::Conflict;
}

fn DocumentLifecycleCtx_conflict_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        DocumentLifecycleEvt::EDIT_SIG => {
            HsmStateRet::SM_HANDLED
        }
        DocumentLifecycleEvt::RELOAD_DISCARD_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_reloading)
        }
        DocumentLifecycleEvt::EXTERNAL_CURRENT_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_dirty)
        }
        DocumentLifecycleEvt::SAVE_SUCCEEDED_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_clean)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn DocumentLifecycleCtx_reloading_entry_(me: &mut DocumentLifecycleCtx) {
    me.phase = DocumentPhase::Reloading;
    me.effects.push(DocumentEffect::ReloadModel);
}

fn DocumentLifecycleCtx_reloading_(me: &mut DocumentLifecycleCtx, event: &DocumentLifecycleEvt) -> HsmStateRet<DocumentLifecycleCtx> {
    match event {
        DocumentLifecycleEvt::RELOAD_OK_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_clean)
        }
        DocumentLifecycleEvt::RELOAD_FAILED_SIG => {
            HsmStateRet::SM_TRANSITION(&DocumentLifecycleCtx_conflict)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}
// ^^^^^^^^^^^^^^ $define_sm${PrivateHsm::DocumentLifecycleCtx} ^^^^^^^^^^^^^^

pub struct DocumentLifecycleHsm {
    hsm: Hsm<DocumentLifecycleCtx>,
    ctx: DocumentLifecycleCtx,
}

impl DocumentLifecycleHsm {
    pub fn new() -> Self {
        let mut ctx = DocumentLifecycleCtx {
            phase: DocumentPhase::Unloaded,
            effects: Vec::new(),
        };
        let hsm = Hsm::<DocumentLifecycleCtx>::init(&mut ctx);
        Self { hsm, ctx }
    }

    pub fn dispatch(&mut self, evt: &DocumentLifecycleEvt) -> Vec<DocumentEffect> {
        self.hsm.dispatch(&mut self.ctx, evt);
        std::mem::take(&mut self.ctx.effects)
    }

    pub fn phase(&self) -> DocumentPhase {
        self.ctx.phase
    }
}