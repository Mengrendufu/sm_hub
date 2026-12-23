use gpui_kit::*;

/// Semantic UI actions resolved from raw input events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    Undo,
    Redo,
    Save,
    ClearFocus,
}

/// GPUI action carrying the semantic action resolved by [`InputRouter`].
#[derive(Clone, Debug, PartialEq, Eq, Action)]
#[action(namespace = sm_hub, no_json)]
pub struct RoutedUiAction {
    pub action: UiAction,
}

/// Key binding specifications: trigger keys and GPUI key context.
/// Escape is intentionally absent: it is dispatched by the app-level
/// keystroke interceptor before focused widgets can consume or stop it.
const KEY_BINDING_SPECS: &[(&'static str, &'static str)] = &[
    ("ctrl-s", "RootView"),
    ("ctrl-z", "RootView"),
    ("ctrl-y", "RootView"),
    ("ctrl-z", "Input"),
    ("ctrl-y", "Input"),
];

/// Input routing component: maps keyboard events to semantic UI actions.
pub struct InputRouter;

impl InputRouter {
    pub fn resolve_keystroke(keystroke: &Keystroke) -> Option<UiAction> {
        let modifiers = keystroke.modifiers;
        let key: &str = &keystroke.key;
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

    pub fn resolve_key(event: &KeyDownEvent) -> Option<UiAction> {
        if event.is_held {
            return None;
        }
        Self::resolve_keystroke(&event.keystroke)
    }

    pub fn bindings() -> Vec<KeyBinding> {
        KEY_BINDING_SPECS
            .iter()
            .map(|&(keys, context)| {
                let action = Self::resolve_key(&key_down_event(keys, false))
                    .expect("key binding spec resolves to a semantic UI action");
                KeyBinding::new(keys, RoutedUiAction { action }, Some(context))
            })
            .collect()
    }
}

fn key_down_event(source: &'static str, is_held: bool) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke::parse(source).expect("valid keystroke"),
        is_held,
        prefer_character_input: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{key_down_event as key_event, InputRouter, UiAction, KEY_BINDING_SPECS};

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

    #[test]
    fn bindings_register_global_and_input_shortcuts() {
        let expected = [
            ("ctrl-s", "RootView", UiAction::Save),
            ("ctrl-z", "RootView", UiAction::Undo),
            ("ctrl-y", "RootView", UiAction::Redo),
            ("ctrl-z", "Input", UiAction::Undo),
            ("ctrl-y", "Input", UiAction::Redo),
        ];
        assert_eq!(KEY_BINDING_SPECS.len(), expected.len());
        for &(keys, context, action) in &expected {
            assert!(KEY_BINDING_SPECS.contains(&(keys, context)));
            assert_eq!(
                InputRouter::resolve_key(&key_event(keys, false)),
                Some(action)
            );
        }
        assert!(!KEY_BINDING_SPECS.iter().any(|&(keys, _)| keys == "escape"));
        assert_eq!(InputRouter::bindings().len(), expected.len());
    }
}
