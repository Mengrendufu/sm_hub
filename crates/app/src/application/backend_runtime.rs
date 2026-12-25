//! Command router and backend composition root.
//!
//! All mutations go through `CommandRouter::dispatch`. State owners are pure
//! and independent; projections are derived on demand.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::application::codegen_runtime::CodegenRuntime;
use crate::application::contracts::{
    Command, DisplayProjection, EditProjection, FieldError, NodeId, PendingEdit,
    RenderProjection, RenderSubjectId, SelectionOrigin, SelectionProjection, ShellProjection,
    WindowId, WindowKind,
};
use crate::application::document_runtime::DocumentRuntime;
use crate::application::file_monitor::FileStatus;
use crate::application::model_core::ModelFormat;
use crate::application::model_file_store::ModelFileStore;
use crate::application::navigation_state::NavigationState;
use crate::application::private_hsms::{DocumentPhase, SavePhase};
use crate::application::projection_service::ProjectionService;
use crate::application::window_runtime::WindowRuntime;

#[derive(PartialEq)]
struct StateStamp {
    doc_revision: u64,
    doc_path: Option<PathBuf>,
    doc_format: Option<ModelFormat>,
    doc_dirty: bool,
    doc_file_status: FileStatus,
    doc_error: Option<String>,
    doc_field_error: Option<FieldError>,
    doc_diagnostics_len: usize,
    doc_undo_len: usize,
    doc_redo_len: usize,
    nav_selection: SelectionProjection,
    nav_revision: u64,
    doc_lifecycle_phase: DocumentPhase,
    doc_save_phase: SavePhase,
    window_revision: u64,
    codegen_revision: u64,
}

pub struct CommandRouter {
    document: DocumentRuntime,
    file_store: ModelFileStore,
    navigation: NavigationState,
    windows: WindowRuntime,
    codegen: CodegenRuntime,
    version: u64,
}

impl Default for CommandRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandRouter {
    pub fn new() -> Self {
        Self {
            document: DocumentRuntime::new(),
            file_store: ModelFileStore::new(),
            navigation: NavigationState::new(),
            windows: WindowRuntime::new(),
            codegen: CodegenRuntime::new(),
            version: 0,
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn dispatch(&mut self, command: Command) -> Result<(), String> {
        let before = self.stamp();
        let result = self.dispatch_inner(command);
        let changed = before != self.stamp();
        if changed || result.is_err() {
            self.version = self.version.wrapping_add(1);
        }
        result
    }

    fn dispatch_inner(&mut self, command: Command) -> Result<(), String> {
        match command {
            Command::OpenModel(path) => {
                self.document.open(&path, &mut self.file_store)?;
                self.reset_for_new_document()?;
                Ok(())
            }
            Command::NewModel(path) => {
                self.document.new_at(path, &mut self.file_store)?;
                self.reset_for_new_document()?;
                Ok(())
            }
            Command::Save { pending } => {
                let result = self.document.save(&pending, &mut self.file_store);
                self.reconcile_after_document_change(true);
                result
            }
            Command::SaveAs { path, pending } => {
                let result = self.document.save_as(&path, &pending, &mut self.file_store);
                self.reconcile_after_document_change(true);
                result
            }
            Command::SetError(error) => {
                self.document.set_error(error);
                Ok(())
            }
            Command::SelectNode { node, origin } => self.select_node(node, origin),
            Command::ClearSelection => {
                self.navigation.clear();
                self.document.clear_field_error();
                Ok(())
            }
            Command::CommitField {
                node,
                target,
                value,
            } => {
                let result = self.document.commit_field(node, target, &value);
                self.reconcile_after_document_change(true);
                result
            }
            Command::ApplyElementAction { node, action } => {
                let result = self.document.apply_element_action(node, action);
                self.reconcile_after_document_change(true);
                result
            }
            Command::AddChoiceBranch { node, else_branch } => {
                let result = self.document.add_choice_branch(node, else_branch);
                self.reconcile_after_document_change(true);
                result
            }
            Command::MoveNode { node, delta } => {
                let result = self.document.move_node(node, delta);
                self.reconcile_after_document_change(true);
                result
            }
            Command::RenamePath { node, new_path } => {
                let result = self.document.rename_path(node, &new_path);
                if result.is_ok() {
                    self.navigation.clear();
                    self.document.clear_field_error();
                }
                self.reconcile_after_document_change(true);
                result
            }
            Command::ReparentFile { source, target } => {
                let result = self.document.reparent_file(source, target);
                if result.is_ok() {
                    self.navigation.clear();
                    self.document.clear_field_error();
                }
                self.reconcile_after_document_change(true);
                result
            }
            Command::Undo => {
                if self.document.undo() {
                    self.reconcile_after_document_change(true);
                }
                Ok(())
            }
            Command::Redo => {
                if self.document.redo() {
                    self.reconcile_after_document_change(true);
                }
                Ok(())
            }
            Command::SetSourceText(text) => {
                self.document.set_source_text(text);
                self.reconcile_after_document_change(true);
                Ok(())
            }
            Command::SetCodegenLanguage(language) => {
                let result = self.document.set_codegen_language(language);
                if result.is_ok() {
                    self.codegen.clear();
                }
                self.reconcile_after_document_change(true);
                result
            }
            Command::GenerateCode { pending } => {
                let result = self.generate_code(&pending);
                self.reconcile_after_document_change(true);
                result
            }
            Command::ToggleWindowMode(id) => {
                self.windows.toggle_mode(id);
                Ok(())
            }
            Command::FocusWindow(id) => {
                self.windows.focus(id);
                Ok(())
            }
            Command::CloseWindow(id) => {
                self.windows.close(id);
                Ok(())
            }
            Command::SetWindowBounds(id, bounds) => {
                self.windows.set_bounds(id, bounds);
                Ok(())
            }
            Command::PollExternal => {
                self.document.poll_external(&mut self.file_store);
                self.reconcile_after_document_change(true);
                Ok(())
            }
        }
    }

    fn reset_for_new_document(&mut self) -> Result<(), String> {
        self.navigation.clear();
        self.windows.clear();
        self.codegen.clear();
        self.document.clear_field_error();
        if self.document.format() == Some(ModelFormat::UModel) {
            let Some(root) = self.document.root_node_id() else {
                return Ok(());
            };
            let subject = RenderSubjectId(root);
            let title = self
                .document
                .render_title_for_subject(subject)
                .unwrap_or_else(|| "model".to_string());
            self.windows
                .open_or_retarget(subject, title, (520.0, 420.0));
        }
        Ok(())
    }

    fn select_node(&mut self, node: NodeId, origin: SelectionOrigin) -> Result<(), String> {
        if self.document.node_index(node).is_none() {
            let message = "selected element is no longer available".to_string();
            self.document.set_error(message.clone());
            return Err(message);
        }
        match self.document.format() {
            Some(ModelFormat::QModel) => match origin {
                SelectionOrigin::Outline => {
                    let tag = self.document.node_tag(node);
                    let is_statechart = tag == Some("statechart");
                    let is_file = tag == Some("file")
                        && self
                            .document
                            .file_path_for_subject(RenderSubjectId(node))
                            .is_some_and(|path| !path.ends_with('/'));
                    let mut selection = SelectionProjection {
                        selected: Some(node),
                        outline: Some(node),
                        render: self.navigation.render(),
                    };
                    if is_statechart {
                        let subject = RenderSubjectId(node);
                        let already_open = self.windows.windows().iter().any(|window| {
                            window.kind == WindowKind::Render && window.subject == subject
                        });
                        selection.render = if already_open { Some(node) } else { None };
                        self.set_selection(selection);
                        let title = self
                            .document
                            .render_title_for_subject(subject)
                            .unwrap_or_else(|| "model".to_string());
                        self.windows.open_for_subject(
                            subject,
                            WindowKind::Render,
                            title,
                            (440.0, 320.0),
                        );
                    } else if is_file {
                        selection.render = Some(node);
                        self.set_selection(selection);
                        let subject = RenderSubjectId(node);
                        let title = self
                            .document
                            .render_title_for_subject(subject)
                            .unwrap_or_else(|| "file".to_string());
                        self.windows.open_for_subject(
                            subject,
                            WindowKind::File,
                            title,
                            (440.0, 230.0),
                        );
                    } else {
                        self.set_selection(selection);
                    }
                }
                SelectionOrigin::Render => {
                    let outline = self.document.outline_owner_node(node);
                    self.set_selection(SelectionProjection {
                        selected: Some(node),
                        outline,
                        render: Some(node),
                    });
                }
            },
            Some(ModelFormat::UModel) => match origin {
                SelectionOrigin::Outline => {
                    let Some(root) = self.document.root_node_id() else {
                        let message = "selected element is no longer available".to_string();
                        self.document.set_error(message.clone());
                        return Err(message);
                    };
                    self.set_selection(SelectionProjection {
                        selected: Some(node),
                        outline: Some(node),
                        render: Some(node),
                    });
                    let subject = RenderSubjectId(root);
                    let title = self
                        .document
                        .render_title_for_subject(subject)
                        .unwrap_or_else(|| "model".to_string());
                    self.windows
                        .open_or_retarget(subject, title, (520.0, 420.0));
                }
                SelectionOrigin::Render => {
                    let outline = self.document.outline_owner_node(node);
                    self.set_selection(SelectionProjection {
                        selected: Some(node),
                        outline,
                        render: Some(node),
                    });
                }
            },
            None => {
                let message = "no model open".to_string();
                self.document.set_error(message.clone());
                return Err(message);
            }
        }
        Ok(())
    }

    fn set_selection(&mut self, selection: SelectionProjection) -> bool {
        let changed = self.navigation.set(selection);
        if changed {
            self.document.clear_field_error();
        }
        changed
    }

    fn generate_code(&mut self, pending: &[PendingEdit]) -> Result<(), String> {
        if let Err(error) = self.document.commit_pending(pending) {
            self.codegen.record_failure(&error);
            return Err(error);
        }
        if self.document.format() != Some(ModelFormat::QModel) {
            let error = "code generation requires a qmodel document".to_string();
            self.codegen.record_failure(&error);
            return Err(error);
        }
        let Some(path) = self.document.path().map(|path| path.to_path_buf()) else {
            let error = "no model file path for code generation".to_string();
            self.codegen.record_failure(&error);
            return Err(error);
        };
        if let Err(error) = self.document.ensure_codegen_stamp() {
            self.codegen.record_failure(&error);
            return Err(error);
        }
        let Some(language) = self.document.codegen_language() else {
            let error = "code generation language is unavailable".to_string();
            self.codegen.record_failure(&error);
            return Err(error);
        };
        let text = self.document.text().to_string();
        let base_dir = path
            .parent()
            .map(|parent| parent.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        self.codegen
            .generate(&text, &base_dir, language)
            .map(|_report| ())
    }

    fn reconcile_after_document_change(&mut self, sync_titles: bool) {
        let selection = self.navigation.selection();
        if let Some(selected) = selection.selected {
            if self.document.node_index(selected).is_none() {
                if self.navigation.clear() {
                    self.document.clear_field_error();
                }
            } else {
                let mut next = selection;
                let mut changed = false;
                if next
                    .outline
                    .is_some_and(|node| self.document.node_index(node).is_none())
                {
                    next.outline = None;
                    changed = true;
                }
                if next
                    .render
                    .is_some_and(|node| self.document.node_index(node).is_none())
                {
                    next.render = None;
                    changed = true;
                }
                if changed && self.navigation.set(next) {
                    self.document.clear_field_error();
                }
            }
        } else {
            let mut next = selection;
            let mut changed = false;
            if next
                .outline
                .is_some_and(|node| self.document.node_index(node).is_none())
            {
                next.outline = None;
                changed = true;
            }
            if next
                .render
                .is_some_and(|node| self.document.node_index(node).is_none())
            {
                next.render = None;
                changed = true;
            }
            if changed && self.navigation.set(next) {
                self.document.clear_field_error();
            }
        }

        if sync_titles {
            self.sync_window_titles();
        }
    }

    fn sync_window_titles(&mut self) {
        let windows: Vec<(WindowId, RenderSubjectId, String)> = self
            .windows
            .windows()
            .iter()
            .map(|window| (window.id, window.subject, window.title.clone()))
            .collect();
        for (id, subject, current) in windows {
            let title = self
                .document
                .render_title_for_subject(subject)
                .unwrap_or(current);
            self.windows.set_title(id, title);
        }
    }

    fn stamp(&self) -> StateStamp {
        let selection = self.navigation.selection();
        StateStamp {
            doc_revision: self.document.revision(),
            doc_path: self.document.path().map(|path| path.to_path_buf()),
            doc_format: self.document.format(),
            doc_dirty: self.document.dirty(),
            doc_file_status: self.document.file_status(),
            doc_error: self.document.error().map(str::to_string),
            doc_field_error: self.document.field_error().cloned(),
            doc_diagnostics_len: self.document.diagnostics().len(),
            doc_undo_len: if self.document.can_undo() { 1 } else { 0 },
            doc_redo_len: if self.document.can_redo() { 1 } else { 0 },
            nav_selection: selection,
            nav_revision: self.navigation.revision(),
            doc_lifecycle_phase: self.document.lifecycle_phase(),
            doc_save_phase: self.document.save_transaction_phase(),
            window_revision: self.windows.revision(),
            codegen_revision: self.codegen.revision(),
        }
    }

    pub fn shell_projection(&self) -> ShellProjection {
        ProjectionService::shell(&self.document, &self.navigation, &self.windows)
    }

    pub fn display_projection(&self) -> DisplayProjection {
        ProjectionService::display(&self.document, &self.navigation, &self.codegen)
    }

    pub fn edit_projection(&self) -> EditProjection {
        ProjectionService::edit(&self.document, &self.navigation)
    }

    pub fn render_projection(
        &self,
        window: WindowId,
        folded: &HashSet<NodeId>,
    ) -> RenderProjection {
        ProjectionService::render(
            &self.document,
            &self.navigation,
            &self.windows,
            window,
            folded,
        )
    }

    pub fn path_text_for_node(&self, node: NodeId) -> String {
        self.document
            .path_text_for_node(node)
            .unwrap_or_default()
    }
}
