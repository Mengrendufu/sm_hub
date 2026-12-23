use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;

use crate::application::contracts::{NodeId, OutlineKind};

/// Transient drag payload for qmodel directory/file rows. This is an
/// independent UI interaction layer: it records which outline row is being
/// dragged while selection focus stays owned by `AppState`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineDragPayload {
    pub node: NodeId,
    pub label: String,
    pub kind: OutlineKind,
}

impl OutlineDragPayload {
    pub fn draggable(kind: OutlineKind) -> bool {
        matches!(kind, OutlineKind::Directory | OutlineKind::File)
    }

    pub fn can_drop(source_kind: OutlineKind, target_kind: OutlineKind) -> bool {
        Self::draggable(source_kind)
            && matches!(target_kind, OutlineKind::Model | OutlineKind::Directory)
    }
}

/// UI subsystem transient drag state. It never changes model data or disk;
/// only `OutlinePane` drops translate a payload into a model path move.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutlineDrag {
    active: Option<OutlineDragPayload>,
}

impl OutlineDrag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, payload: OutlineDragPayload) -> bool {
        if !OutlineDragPayload::draggable(payload.kind) {
            return false;
        }
        let changed = self.active.as_ref() != Some(&payload);
        self.active = Some(payload);
        changed
    }

    pub fn finish(&mut self) -> Option<OutlineDragPayload> {
        self.active.take()
    }

    pub fn clear(&mut self) -> bool {
        self.active.take().is_some()
    }

    pub fn active(&self) -> Option<&OutlineDragPayload> {
        self.active.as_ref()
    }

    pub fn accepts_drop(&self, target_kind: OutlineKind) -> bool {
        self.active
            .as_ref()
            .is_some_and(|payload| OutlineDragPayload::can_drop(payload.kind, target_kind))
    }
}

/// Minimal floating preview under the pointer during an outline drag.
pub struct OutlineDragPreview {
    label: String,
}

impl OutlineDragPreview {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl Render for OutlineDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .px_2()
            .py_1()
            .rounded(theme.radius)
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .text_sm()
            .text_color(theme.foreground)
            .child(self.label.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{OutlineDrag, OutlineDragPayload};
    use crate::application::contracts::{NodeId, OutlineKind};

    fn payload(node: u64, kind: OutlineKind) -> OutlineDragPayload {
        OutlineDragPayload {
            node: NodeId(node),
            label: format!("node-{node}"),
            kind,
        }
    }

    #[test]
    fn drag_lifecycle_is_independent_from_selection_focus() {
        let mut drag = OutlineDrag::new();
        let payload = payload(1, OutlineKind::Directory);
        assert!(drag.begin(payload.clone()));
        assert_eq!(drag.active(), Some(&payload));
        assert!(drag.accepts_drop(OutlineKind::Directory));
        assert!(drag.accepts_drop(OutlineKind::Model));
        assert!(!drag.accepts_drop(OutlineKind::File));
        assert_eq!(drag.finish(), Some(payload));
        assert_eq!(drag.active(), None);
        assert!(!drag.accepts_drop(OutlineKind::Directory));
    }

    #[test]
    fn only_qmodel_directory_and_file_are_draggable() {
        let mut drag = OutlineDrag::new();
        assert!(!drag.begin(payload(1, OutlineKind::Package)));
        assert!(!drag.begin(payload(2, OutlineKind::Class)));
        assert!(drag.begin(payload(3, OutlineKind::File)));
        assert_eq!(drag.finish().unwrap().node, NodeId(3));
    }
}
