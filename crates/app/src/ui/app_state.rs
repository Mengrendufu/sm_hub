//! GPUI-facing facade over the pure backend. Holds no business state beyond
//! the command router and notifies the component on changes.

use std::collections::HashSet;

use gpui_kit::*;

use crate::application::backend_runtime::CommandRouter;
use crate::application::contracts::{
    Command, DisplayProjection, EditProjection, NodeId, RenderProjection, ShellProjection, WindowId,
};

pub struct AppState {
    backend: CommandRouter,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            backend: CommandRouter::new(),
        }
    }

    pub fn dispatch(&mut self, command: Command, cx: &mut Context<Self>) -> Result<(), String> {
        let before = self.backend.version();
        let result = self.backend.dispatch(command);
        if self.backend.version() != before || result.is_err() {
            cx.notify();
        }
        result
    }

    pub fn shell_projection(&self) -> ShellProjection {
        self.backend.shell_projection()
    }

    pub fn display_projection(&self) -> DisplayProjection {
        self.backend.display_projection()
    }

    pub fn edit_projection(&self) -> EditProjection {
        self.backend.edit_projection()
    }

    pub fn render_projection(
        &self,
        window: WindowId,
        folded: &HashSet<NodeId>,
    ) -> RenderProjection {
        self.backend.render_projection(window, folded)
    }

    pub fn path_text_for_node(&self, node: NodeId) -> String {
        self.backend.path_text_for_node(node)
    }
}
