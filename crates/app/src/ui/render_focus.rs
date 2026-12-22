/// Transient render hover state. Selection focus is owned separately by the
/// persistent selected key; hover is an orthogonal transient focus layer.
/// Mouse leave only clears this hover layer and never changes selection.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HoverTarget {
    token: usize,
    key: String,
}

#[derive(Clone, Debug, Default)]
pub struct RenderFocus {
    hovered: Option<HoverTarget>,
}

impl RenderFocus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enter a hover target identified by its overlay token. A stale leave
    /// event from a previous target can no longer clear the new hover.
    pub fn enter_hovered(&mut self, token: usize, key: String) -> bool {
        if self
            .hovered
            .as_ref()
            .is_some_and(|current| current.token == token && current.key == key)
        {
            return false;
        }
        self.hovered = Some(HoverTarget { token, key });
        true
    }

    /// Leave only if this overlay still owns the active hover target.
    pub fn leave_hovered(&mut self, token: usize) -> bool {
        if self
            .hovered
            .as_ref()
            .is_some_and(|current| current.token == token)
        {
            self.hovered = None;
            return true;
        }
        false
    }

    pub fn clear_hover(&mut self) -> bool {
        if self.hovered.take().is_some() {
            return true;
        }
        false
    }

    /// The transient hover focus key, kept independent from the persistent
    /// clicked/selection focus key.
    pub fn hovered_key(&self) -> Option<&str> {
        self.hovered.as_ref().map(|target| target.key.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::RenderFocus;

    #[test]
    fn hover_is_an_independent_transient_key() {
        let mut focus = RenderFocus::new();
        assert_eq!(focus.hovered_key(), None);

        assert!(focus.enter_hovered(1, "hovered".into()));
        assert!(!focus.enter_hovered(1, "hovered".into()));
        assert_eq!(focus.hovered_key(), Some("hovered"));

        assert!(focus.leave_hovered(1));
        assert!(!focus.leave_hovered(1));
        assert_eq!(focus.hovered_key(), None);
    }

    #[test]
    fn stale_leave_does_not_clear_the_new_hover_target() {
        let mut focus = RenderFocus::new();
        assert!(focus.enter_hovered(1, "row-a".into()));
        // Moving to the next row can deliver the new enter before the old
        // leave; the old token must not erase the new hover.
        assert!(focus.enter_hovered(2, "row-b".into()));
        assert!(!focus.leave_hovered(1));
        assert_eq!(focus.hovered_key(), Some("row-b"));
        assert!(focus.leave_hovered(2));
        assert_eq!(focus.hovered_key(), None);

        assert!(!focus.clear_hover());
    }
}
