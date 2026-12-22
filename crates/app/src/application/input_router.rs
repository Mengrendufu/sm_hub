use gpui_kit::*;

/// Semantic UI actions resolved from raw input events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    Undo,
    Redo,
    Save,
    ClearFocus,
}

/// Input routing component: maps keyboard events to semantic UI actions.
pub struct InputRouter;

impl InputRouter {
    pub fn resolve_key(event: &KeyDownEvent) -> Option<UiAction> {
        if event.is_held {
            return None;
        }

        let modifiers = event.keystroke.modifiers;
        let key: &str = &event.keystroke.key;
        if key.eq_ignore_ascii_case("escape") {
            return (!modifiers.control
                && !modifiers.alt
                && !modifiers.shift
                && !modifiers.platform
                && !modifiers.function)
                .then_some(UiAction::ClearFocus);
        }
        if !modifiers.control
            || modifiers.alt
            || modifiers.shift
            || modifiers.platform
            || modifiers.function
        {
            return None;
        }

        if key.eq_ignore_ascii_case("z") {
            Some(UiAction::Undo)
        } else if key.eq_ignore_ascii_case("y") {
            Some(UiAction::Redo)
        } else if key.eq_ignore_ascii_case("s") {
            Some(UiAction::Save)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{KeyDownEvent, Keystroke};

    use super::{InputRouter, UiAction};

    fn key_event(source: &'static str, is_held: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(source).expect("valid keystroke"),
            is_held,
            prefer_character_input: false,
        }
    }

    #[test]
    fn maps_single_step_undo_redo_shortcuts_only() {
        assert_eq!(
            InputRouter::resolve_key(&key_event("ctrl-z", false)),
            Some(UiAction::Undo)
        );
        assert_eq!(
            InputRouter::resolve_key(&key_event("ctrl-y", false)),
            Some(UiAction::Redo)
        );
        assert_eq!(
            InputRouter::resolve_key(&key_event("ctrl-s", false)),
            Some(UiAction::Save)
        );
        assert_eq!(
            InputRouter::resolve_key(&key_event("escape", false)),
            Some(UiAction::ClearFocus)
        );

        assert_eq!(InputRouter::resolve_key(&key_event("ctrl-z", true)), None);
        assert_eq!(InputRouter::resolve_key(&key_event("ctrl-y", true)), None);
        assert_eq!(InputRouter::resolve_key(&key_event("escape", true)), None);
        assert_eq!(
            InputRouter::resolve_key(&key_event("ctrl-escape", false)),
            None
        );
        assert_eq!(
            InputRouter::resolve_key(&key_event("shift-escape", false)),
            None
        );
        assert_eq!(
            InputRouter::resolve_key(&key_event("ctrl-shift-z", false)),
            None
        );
        assert_eq!(
            InputRouter::resolve_key(&key_event("ctrl-alt-y", false)),
            None
        );
        assert_eq!(InputRouter::resolve_key(&key_event("ctrl-c", false)), None);
    }
}
