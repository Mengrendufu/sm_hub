//! Shared frontend/backend contracts.
//!
//! Frontend components may only send `Command` values into `AppState` and
//! render from the immutable projection snapshots defined here. Backend state
//! owners never expose mutable state or string keys across this boundary.

use std::path::PathBuf;

use qmodel_core::xml as qxml;

use crate::application::file_monitor::FileStatus;
use crate::application::model_core::{ModelDiagnostic, ModelFormat};
use crate::application::model_editing::{ElementAction, InspectorEdit, ModelEditKind};
use crate::application::model_layout::{QModelLayout, UModelLayout};

/// Stable in-session identity of a model node. It is preserved across
/// canonical rewrites, renames, sibling moves, and undo/redo. It is never a
/// structural path, name, or render/outline key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

/// Stable identity of a renderable model subject (a qmodel statechart or a
/// whole umodel document). Floating windows store this instead of view keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RenderSubjectId(pub NodeId);

pub type WindowId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Diagram,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Render,
    File,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowView {
    pub id: WindowId,
    pub title: String,
    pub bounds: FloatingBounds,
    pub subject: RenderSubjectId,
    pub mode: RenderMode,
    pub kind: WindowKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOrigin {
    Outline,
    Render,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionProjection {
    pub selected: Option<NodeId>,
    pub outline: Option<NodeId>,
    pub render: Option<NodeId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineKind {
    Model,
    Package,
    Directory,
    File,
    Subsystem,
    Component,
    Interface,
    Class,
    Statechart,
    Attribute,
    Operation,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineRow {
    pub id: NodeId,
    pub kind: OutlineKind,
    pub label: String,
    pub meta: String,
    pub children: Vec<OutlineRow>,
    pub has_statechart: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingEdit {
    pub node: NodeId,
    pub target: ModelEditKind,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldError {
    pub target: ModelEditKind,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodegenLanguage {
    C,
    Rust,
}

impl CodegenLanguage {
    pub fn label(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::Rust => "Rust",
        }
    }

    pub fn from_label(value: &str) -> Option<Self> {
        match value {
            "C" => Some(Self::C),
            "Rust" => Some(Self::Rust),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodegenStatus {
    pub message: String,
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    OpenModel(PathBuf),
    NewModel(PathBuf),
    Save {
        pending: Vec<PendingEdit>,
    },
    SaveAs {
        path: PathBuf,
        pending: Vec<PendingEdit>,
    },
    SetError(String),
    SelectNode {
        node: NodeId,
        origin: SelectionOrigin,
    },
    ClearSelection,
    CommitField {
        node: NodeId,
        target: ModelEditKind,
        value: String,
    },
    ApplyElementAction {
        node: NodeId,
        action: ElementAction,
    },
    AddChoiceBranch {
        node: NodeId,
        else_branch: bool,
    },
    MoveNode {
        node: NodeId,
        delta: i32,
    },
    RenamePath {
        node: NodeId,
        new_path: String,
    },
    ReparentFile {
        source: NodeId,
        target: NodeId,
    },
    Undo,
    Redo,
    SetSourceText(String),
    SetCodegenLanguage(CodegenLanguage),
    GenerateCode {
        pending: Vec<PendingEdit>,
    },
    ToggleWindowMode(WindowId),
    FocusWindow(WindowId),
    CloseWindow(WindowId),
    SetWindowBounds(WindowId, FloatingBounds),
    PollExternal,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectorInfo {
    pub title: String,
    pub fields: Vec<(String, String)>,
    pub edits: Vec<InspectorEdit>,
}

/// Read-only projection for the application shell: action availability and
/// floating-window metadata. It never exposes mutable state owners.
#[derive(Clone, Debug, Default)]
pub struct ShellProjection {
    pub has_document: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub can_generate: bool,
    pub codegen_language: Option<CodegenLanguage>,
    pub windows: Vec<WindowView>,
    pub focused_window: Option<WindowId>,
}

/// Read-only projection for outline/status display.
#[derive(Clone, Debug)]
pub struct DisplayProjection {
    pub has_document: bool,
    pub path: Option<PathBuf>,
    pub format: Option<ModelFormat>,
    pub dirty: bool,
    pub file_status: FileStatus,
    pub diagnostics: Vec<ModelDiagnostic>,
    pub error: Option<String>,
    pub outline: Vec<OutlineRow>,
    pub selection: SelectionProjection,
    pub codegen_status: Option<CodegenStatus>,
}

/// Read-only projection for inspector and source-editing surfaces.
#[derive(Clone, Debug)]
pub struct EditProjection {
    pub has_document: bool,
    pub selected: Option<NodeId>,
    pub info: Option<InspectorInfo>,
    pub dirty: bool,
    pub revision: u64,
    pub source_text: String,
    pub field_error: Option<FieldError>,
    pub diagnostics: Vec<ModelDiagnostic>,
}

/// Read-only projection for one floating render window. Layout row/relation
/// identity is expressed with stable `NodeId`s; rows retain their XML node
/// index only for layout geometry and do not expose string selection keys.
#[derive(Clone, Debug)]
pub enum RenderProjection {
    Statechart {
        doc: qxml::Doc,
        node_ids: Vec<NodeId>,
        selected: Option<NodeId>,
        fallback: String,
        layout: QModelLayout,
        diagnostics: Vec<ModelDiagnostic>,
    },
    UModelLayout {
        node_ids: Vec<NodeId>,
        selected: Option<NodeId>,
        fallback: String,
        layout: UModelLayout,
    },
    Text {
        text: String,
    },
    File {
        node: NodeId,
        path: String,
        text: String,
    },
}
