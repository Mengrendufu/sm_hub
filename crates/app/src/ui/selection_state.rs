use gpui_kit::*;

/// Persistent selection projection owned by the UI shell: the inspector key,
/// the Outline node key, and the Render layout row key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub key: Option<String>,
    pub outline_key: Option<String>,
    pub render_key: Option<String>,
}

/// Single owner of persistent selection state. Components read projections
/// from here and emit semantic intents instead of keeping local copies.
#[derive(Default)]
pub struct SelectionState {
    selection: Selection,
}

impl SelectionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn key(&self) -> Option<&str> {
        self.selection.key.as_deref()
    }

    pub fn outline_key(&self) -> Option<&str> {
        self.selection.outline_key.as_deref()
    }

    pub fn render_key(&self) -> Option<&str> {
        self.selection.render_key.as_deref()
    }

    pub fn set(&mut self, selection: Selection, cx: &mut Context<Self>) {
        if self.replace(selection) {
            cx.notify();
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set(Selection::default(), cx);
    }

    fn replace(&mut self, selection: Selection) -> bool {
        if self.selection == selection {
            return false;
        }
        self.selection = selection;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Selection, SelectionState};

    #[test]
    fn replace_reports_only_actual_changes() {
        let mut state = SelectionState::new();
        assert!(!state.replace(Selection::default()));

        let selection = Selection {
            key: Some("state".into()),
            outline_key: Some("state".into()),
            render_key: Some("state".into()),
        };
        assert!(state.replace(selection.clone()));
        assert_eq!(state.key(), Some("state"));
        assert_eq!(state.outline_key(), Some("state"));
        assert_eq!(state.render_key(), Some("state"));

        assert!(!state.replace(selection));
        assert!(state.replace(Selection::default()));
        assert_eq!(state.key(), None);
        assert_eq!(state.outline_key(), None);
        assert_eq!(state.render_key(), None);
    }

    #[test]
    fn projections_can_be_set_independently() {
        let mut state = SelectionState::new();
        assert!(state.replace(Selection {
            key: None,
            outline_key: None,
            render_key: Some("statechart".into()),
        }));
        assert_eq!(state.key(), None);
        assert_eq!(state.outline_key(), None);
        assert_eq!(state.render_key(), Some("statechart"));
    }
}
