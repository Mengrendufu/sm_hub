//! Persistent selection projection owning stable `NodeId`s only.

use crate::application::contracts::{NodeId, SelectionProjection};

#[derive(Clone, Debug, Default)]
pub struct NavigationState {
    selection: SelectionProjection,
    revision: u64,
}

impl NavigationState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn selection(&self) -> SelectionProjection {
        self.selection
    }

    pub fn render(&self) -> Option<NodeId> {
        self.selection.render
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn set(&mut self, selection: SelectionProjection) -> bool {
        if self.selection == selection {
            return false;
        }
        self.selection = selection;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn clear(&mut self) -> bool {
        let changed = self.set(SelectionProjection::default());
        if !changed {
            // An explicit clear is still an observable focus boundary: render
            // views rely on the projection revision to drop local hover focus.
            self.revision = self.revision.wrapping_add(1);
        }
        changed
    }
}
