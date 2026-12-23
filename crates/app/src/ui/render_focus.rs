use crate::application::contracts::NodeId;

/// Transient render hover state. Selection focus is owned separately by the
/// persistent selected node; hover is an orthogonal transient focus layer.
/// Mouse leave only clears this hover layer and never changes selection.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HoverTarget {
    token: usize,
    node: NodeId,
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
    pub fn enter_hovered(&mut self, token: usize, node: NodeId) -> bool {
        if self
            .hovered
            .as_ref()
            .is_some_and(|current| current.token == token && current.node == node)
        {
            return false;
        }
        self.hovered = Some(HoverTarget { token, node });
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

    /// The transient hovered node, kept independent from the persistent
    /// clicked/selection node.
    pub fn hovered_node(&self) -> Option<NodeId> {
        self.hovered.as_ref().map(|target| target.node)
    }
}

#[cfg(test)]
mod tests {
    use super::RenderFocus;
    use crate::application::contracts::NodeId;

    #[test]
    fn hover_is_an_independent_transient_node() {
        let mut focus = RenderFocus::new();
        assert_eq!(focus.hovered_node(), None);

        assert!(focus.enter_hovered(1, NodeId(10)));
        assert!(!focus.enter_hovered(1, NodeId(10)));
        assert_eq!(focus.hovered_node(), Some(NodeId(10)));

        assert!(focus.leave_hovered(1));
        assert!(!focus.leave_hovered(1));
        assert_eq!(focus.hovered_node(), None);
    }

    #[test]
    fn stale_leave_does_not_clear_the_new_hover_target() {
        let mut focus = RenderFocus::new();
        assert!(focus.enter_hovered(1, NodeId(1)));
        // Moving to the next row can deliver the new enter before the old
        // leave; the old token must not erase the new hover.
        assert!(focus.enter_hovered(2, NodeId(2)));
        assert!(!focus.leave_hovered(1));
        assert_eq!(focus.hovered_node(), Some(NodeId(2)));
        assert!(focus.leave_hovered(2));
        assert_eq!(focus.hovered_node(), None);

        assert!(!focus.clear_hover());
    }
}
