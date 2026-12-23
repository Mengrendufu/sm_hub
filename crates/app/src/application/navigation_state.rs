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
        self.set(SelectionProjection::default())
    }
}
