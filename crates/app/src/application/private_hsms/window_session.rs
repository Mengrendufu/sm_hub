#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types, unused_variables, dead_code)]

use rs_hsm_::{Hsm, HsmStateRet, HsmTrait, SM_HSM_TOP, SM_State, StateRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPhase {
    Diagram,
    Source,
    Closing,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowEffect {
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowSessionEvt {
    TOGGLE_SIG,
    CLOSE_SIG,
    FINALIZE_SIG,
}

// vvvvvvvvvvvvvvv $declare_ao${PrivateHsm::WindowSessionCtx} vvvvvvvvvvvvvvvv
pub struct WindowSessionCtx {
    phase: WindowPhase,
    effects: Vec<WindowEffect>,
}
// ^^^^^^^^^^^^^^^ $declare_ao${PrivateHsm::WindowSessionCtx} ^^^^^^^^^^^^^^^^

// vvvvvvvvvvvvvvvv $define_sm${PrivateHsm::WindowSessionCtx} vvvvvvvvvvvvvvvv
impl HsmTrait for WindowSessionCtx {
    type Event = WindowSessionEvt;

    fn top_initial(me: &mut Self) -> StateRef<Self> {
        &WindowSessionCtx_diagram
    }
}

static WindowSessionCtx_diagram: SM_State<WindowSessionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(WindowSessionCtx_diagram_entry_),
    exit: None,
    handler: WindowSessionCtx_diagram_,
};

static WindowSessionCtx_source: SM_State<WindowSessionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(WindowSessionCtx_source_entry_),
    exit: None,
    handler: WindowSessionCtx_source_,
};

static WindowSessionCtx_closing: SM_State<WindowSessionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(WindowSessionCtx_closing_entry_),
    exit: None,
    handler: WindowSessionCtx_closing_,
};

static WindowSessionCtx_closed: SM_State<WindowSessionCtx> = SM_State {
    parent: SM_HSM_TOP,
    init: None,
    entry: Some(WindowSessionCtx_closed_entry_),
    exit: None,
    handler: WindowSessionCtx_closed_,
};

fn WindowSessionCtx_diagram_entry_(me: &mut WindowSessionCtx) {
    me.phase = WindowPhase::Diagram;
}

fn WindowSessionCtx_diagram_(me: &mut WindowSessionCtx, event: &WindowSessionEvt) -> HsmStateRet<WindowSessionCtx> {
    match event {
        WindowSessionEvt::TOGGLE_SIG => {
            HsmStateRet::SM_TRANSITION(&WindowSessionCtx_source)
        }
        WindowSessionEvt::CLOSE_SIG => {
            me.effects.push(WindowEffect::Close);
            HsmStateRet::SM_TRANSITION(&WindowSessionCtx_closing)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn WindowSessionCtx_source_entry_(me: &mut WindowSessionCtx) {
    me.phase = WindowPhase::Source;
}

fn WindowSessionCtx_source_(me: &mut WindowSessionCtx, event: &WindowSessionEvt) -> HsmStateRet<WindowSessionCtx> {
    match event {
        WindowSessionEvt::TOGGLE_SIG => {
            HsmStateRet::SM_TRANSITION(&WindowSessionCtx_diagram)
        }
        WindowSessionEvt::CLOSE_SIG => {
            me.effects.push(WindowEffect::Close);
            HsmStateRet::SM_TRANSITION(&WindowSessionCtx_closing)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn WindowSessionCtx_closing_entry_(me: &mut WindowSessionCtx) {
    me.phase = WindowPhase::Closing;
}

fn WindowSessionCtx_closing_(me: &mut WindowSessionCtx, event: &WindowSessionEvt) -> HsmStateRet<WindowSessionCtx> {
    match event {
        WindowSessionEvt::FINALIZE_SIG => {
            HsmStateRet::SM_TRANSITION(&WindowSessionCtx_closed)
        }
        _ => HsmStateRet::SM_SUPER,
    }
}

fn WindowSessionCtx_closed_entry_(me: &mut WindowSessionCtx) {
    me.phase = WindowPhase::Closed;
}

fn WindowSessionCtx_closed_(me: &mut WindowSessionCtx, event: &WindowSessionEvt) -> HsmStateRet<WindowSessionCtx> {
    match event {
        _ => HsmStateRet::SM_SUPER,
    }
}
// ^^^^^^^^^^^^^^^^ $define_sm${PrivateHsm::WindowSessionCtx} ^^^^^^^^^^^^^^^^

pub struct WindowSessionHsm {
    hsm: Hsm<WindowSessionCtx>,
    ctx: WindowSessionCtx,
}

impl WindowSessionHsm {
    pub fn new() -> Self {
        let mut ctx = WindowSessionCtx {
            phase: WindowPhase::Diagram,
            effects: Vec::new(),
        };
        let hsm = Hsm::<WindowSessionCtx>::init(&mut ctx);
        Self { hsm, ctx }
    }

    pub fn dispatch(&mut self, evt: &WindowSessionEvt) -> Vec<WindowEffect> {
        self.hsm.dispatch(&mut self.ctx, evt);
        std::mem::take(&mut self.ctx.effects)
    }

    pub fn phase(&self) -> WindowPhase {
        self.ctx.phase
    }
}