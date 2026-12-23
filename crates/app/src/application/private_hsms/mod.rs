//! Generated private state aggregates. Source is the single project qmodel
//! `models/sm.qmodel` (package PrivateHsm); regenerate with
//! `cargo run -p sm_hub -- generate models/sm.qmodel`. Do not edit generated files directly.

pub mod document_lifecycle;
pub mod input_context;
pub mod save_transaction;
pub mod window_session;

pub use document_lifecycle::{DocumentLifecycleEvt, DocumentLifecycleHsm, DocumentPhase};
pub use input_context::{InputContextEvt, InputContextHsm, InputEffect};
pub use save_transaction::{SaveEffect, SavePhase, SaveTransactionEvt, SaveTransactionHsm};
pub use window_session::{WindowEffect, WindowPhase, WindowSessionEvt, WindowSessionHsm};

#[cfg(test)]
mod tests {
    use super::document_lifecycle::{
        DocumentEffect, DocumentLifecycleEvt, DocumentPhase,
    };
    use super::input_context::{InputContextEvt, InputEffect, InputPhase};
    use super::save_transaction::{SaveEffect, SavePhase};
    use super::window_session::{WindowEffect, WindowPhase};
    use super::{
        DocumentLifecycleHsm, InputContextHsm, SaveTransactionHsm, WindowSessionHsm,
    };

    #[test]
    fn document_lifecycle_hsm_tracks_clean_dirty_conflict_and_reload() {
        let mut hsm = DocumentLifecycleHsm::new();
        assert_eq!(hsm.phase(), DocumentPhase::Unloaded);
        let effects = hsm.dispatch(&DocumentLifecycleEvt::OPEN_SIG);
        assert!(effects.contains(&DocumentEffect::LoadModel));
        assert_eq!(hsm.phase(), DocumentPhase::Loading);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::LOAD_OK_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Clean);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::EDIT_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Dirty);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::TEXT_CLEAN_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Clean);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::EDIT_SIG);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::EXTERNAL_CHANGED_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Conflict);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::EXTERNAL_CURRENT_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Dirty);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::EXTERNAL_CHANGED_SIG);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::RELOAD_DISCARD_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Reloading);
        let _ = hsm.dispatch(&DocumentLifecycleEvt::RELOAD_OK_SIG);
        assert_eq!(hsm.phase(), DocumentPhase::Clean);
    }

    #[test]
    fn save_transaction_hsm_requests_baseline_write_and_commit_in_order() {
        let mut hsm = SaveTransactionHsm::new();
        assert_eq!(hsm.phase(), SavePhase::Idle);
        let effects = hsm.dispatch(&super::SaveTransactionEvt::START_SIG);
        assert_eq!(effects, vec![SaveEffect::CheckBaseline]);
        let effects = hsm.dispatch(&super::SaveTransactionEvt::BASELINE_OK_SIG);
        assert_eq!(effects, vec![SaveEffect::WriteFile]);
        let effects = hsm.dispatch(&super::SaveTransactionEvt::WRITE_OK_SIG);
        assert_eq!(effects, vec![SaveEffect::CommitBaseline]);
        let effects = hsm.dispatch(&super::SaveTransactionEvt::COMMIT_OK_SIG);
        assert_eq!(effects, vec![SaveEffect::Saved]);
        assert_eq!(hsm.phase(), SavePhase::Idle);

        let effects = hsm.dispatch(&super::SaveTransactionEvt::START_SIG);
        assert_eq!(effects, vec![SaveEffect::CheckBaseline]);
        let effects = hsm.dispatch(&super::SaveTransactionEvt::CONFLICT_SIG);
        assert_eq!(effects, vec![SaveEffect::Fail]);
        assert_eq!(hsm.phase(), SavePhase::Idle);
    }

    #[test]
    fn window_session_hsm_owns_mode_and_close_lifecycle() {
        let mut hsm = WindowSessionHsm::new();
        assert_eq!(hsm.phase(), WindowPhase::Diagram);
        let _ = hsm.dispatch(&super::WindowSessionEvt::TOGGLE_SIG);
        assert_eq!(hsm.phase(), WindowPhase::Source);
        let _ = hsm.dispatch(&super::WindowSessionEvt::TOGGLE_SIG);
        assert_eq!(hsm.phase(), WindowPhase::Diagram);
        let effects = hsm.dispatch(&super::WindowSessionEvt::CLOSE_SIG);
        assert_eq!(effects, vec![WindowEffect::Close]);
        assert_eq!(hsm.phase(), WindowPhase::Closing);
        let _ = hsm.dispatch(&super::WindowSessionEvt::FINALIZE_SIG);
        assert_eq!(hsm.phase(), WindowPhase::Closed);
    }

    #[test]
    fn input_context_hsm_prioritizes_escape_and_modal_blocks_global_actions() {
        let mut hsm = InputContextHsm::new();
        assert_eq!(hsm.phase(), InputPhase::Normal);
        let effects = hsm.dispatch(&InputContextEvt::ESCAPE_SIG);
        assert_eq!(effects, vec![InputEffect::ClearSelection]);
        let _ = hsm.dispatch(&InputContextEvt::POPUP_OPEN_SIG);
        assert_eq!(hsm.phase(), InputPhase::PopupOpen);
        let effects = hsm.dispatch(&InputContextEvt::ESCAPE_SIG);
        assert_eq!(effects, vec![InputEffect::CloseOverlay]);
        assert_eq!(hsm.phase(), InputPhase::Normal);
        let _ = hsm.dispatch(&InputContextEvt::MODAL_OPEN_SIG);
        assert_eq!(hsm.phase(), InputPhase::Modal);
        assert!(hsm.dispatch(&InputContextEvt::SAVE_SIG).is_empty());
        assert!(hsm.dispatch(&InputContextEvt::UNDO_SIG).is_empty());
        assert!(hsm.dispatch(&InputContextEvt::REDO_SIG).is_empty());
        let effects = hsm.dispatch(&InputContextEvt::ESCAPE_SIG);
        assert_eq!(effects, vec![InputEffect::CloseOverlay]);
        assert_eq!(hsm.phase(), InputPhase::Normal);
        let effects = hsm.dispatch(&InputContextEvt::SAVE_SIG);
        assert_eq!(effects, vec![InputEffect::Save]);
    }
}
