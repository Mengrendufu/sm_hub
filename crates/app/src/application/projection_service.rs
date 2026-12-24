//! Pure immutable projections derived from backend state owners.

use std::collections::HashSet;

use crate::application::codegen_runtime::CodegenRuntime;
use crate::application::contracts::{
    DisplayProjection, EditProjection, NodeId, RenderProjection, ShellProjection, WindowId,
};
use crate::application::document_runtime::DocumentRuntime;
use crate::application::model_core::{ModelFormat, ParsedModel};
use crate::application::model_layout::ModelLayout;
use crate::application::navigation_state::NavigationState;
use crate::application::window_runtime::WindowRuntime;

pub struct ProjectionService;

impl ProjectionService {
    pub fn shell(
        document: &DocumentRuntime,
        navigation: &NavigationState,
        windows: &WindowRuntime,
    ) -> ShellProjection {
        let selection = navigation.selection();
        let (can_move_up, can_move_down) = selection
            .selected
            .map(|node| document.can_move_node(node))
            .unwrap_or((false, false));
        ShellProjection {
            has_document: document.has_document(),
            can_undo: document.can_undo(),
            can_redo: document.can_redo(),
            can_move_up,
            can_move_down,
            can_generate: document.format() == Some(ModelFormat::QModel),
            codegen_language: document.codegen_language(),
            windows: windows.window_views(),
            focused_window: windows.focused(),
        }
    }

    pub fn display(
        document: &DocumentRuntime,
        navigation: &NavigationState,
        codegen: &CodegenRuntime,
    ) -> DisplayProjection {
        DisplayProjection {
            has_document: document.has_document(),
            path: document.path().map(|path| path.to_path_buf()),
            format: document.format(),
            dirty: document.dirty(),
            file_status: document.file_status(),
            diagnostics: document.diagnostics().to_vec(),
            error: document.error().map(str::to_string),
            outline: document.outline().to_vec(),
            selection: navigation.selection(),
            codegen_status: codegen.status().cloned(),
        }
    }

    pub fn edit(document: &DocumentRuntime, navigation: &NavigationState) -> EditProjection {
        let selected = navigation.selection().selected;
        EditProjection {
            has_document: document.has_document(),
            selected,
            info: selected.and_then(|node| document.inspector_info(node)),
            dirty: document.dirty(),
            revision: document.revision(),
            source_text: document.text().to_string(),
            field_error: document.field_error().cloned(),
            diagnostics: document.diagnostics().to_vec(),
        }
    }

    pub fn render(
        document: &DocumentRuntime,
        navigation: &NavigationState,
        windows: &WindowRuntime,
        window: WindowId,
        folded: &HashSet<NodeId>,
    ) -> RenderProjection {
        let subject = windows.window(window).map(|entry| entry.subject);
        if let Some(subject) = subject
            && let Some((path, text)) = document.file_template_for_subject(subject)
        {
            return RenderProjection::File {
                node: subject.0,
                path,
                text,
            };
        }
        let selected = navigation.render();
        let folded_keys = document.folded_layout_keys(folded);
        let node_ids = document.catalog().node_ids().to_vec();

        match document.parsed() {
            Some(ParsedModel::QModel(doc)) => {
                match document.statechart_subject(subject) {
                    Some((class_node, statechart_node)) => {
                        let layout = ModelLayout::statechart_layout(
                            doc,
                            class_node,
                            statechart_node,
                            &folded_keys,
                        );
                        let fallback = document.source_for_index(statechart_node);
                        RenderProjection::Statechart {
                            doc: doc.clone(),
                            node_ids,
                            selected,
                            fallback,
                            layout,
                            diagnostics: document.diagnostics().to_vec(),
                        }
                    }
                    None => RenderProjection::Text {
                        text: document.text().to_string(),
                    },
                }
            }
            Some(ParsedModel::UModel(doc)) => {
                let layout = ModelLayout::umodel_layout(doc, &folded_keys);
                let fallback = document.source_for_index(doc.root);
                RenderProjection::UModelLayout {
                    node_ids,
                    selected,
                    fallback,
                    layout,
                }
            }
            None => RenderProjection::Text {
                text: document.text().to_string(),
            },
        }
    }
}
