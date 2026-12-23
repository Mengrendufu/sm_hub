use std::collections::HashSet;

use qmodel_core::xml as qxml;
use umodel_core::xml as uxml;

pub use qmodel_core::layout::{
    Layout as QModelLayout, Part as QModelPart, PartStyle, RowKind as QModelRowKind,
};
pub use umodel_core::layout::{
    InterfaceRole, Layout as UModelLayout, RelKind, RowKind as UModelRowKind,
};

/// Pure backend facade over qmodel/umodel layout computation.
///
/// Keeps UI code decoupled from the concrete layout core crates while
/// preserving row/link owner identities across layout calls.
pub struct ModelLayout;

impl ModelLayout {
    pub fn statechart_layout(
        doc: &qxml::Doc,
        class_node: usize,
        statechart_node: usize,
        folded: &HashSet<String>,
    ) -> QModelLayout {
        qmodel_core::layout::layout_statechart(doc, class_node, statechart_node, folded, false, true)
    }

    pub fn umodel_layout(doc: &uxml::Doc, folded: &HashSet<String>) -> UModelLayout {
        umodel_core::layout::layout(doc, folded)
    }

    pub fn qmodel_node_key(doc: &qxml::Doc, idx: usize) -> String {
        qmodel_core::layout::node_key(doc, idx)
    }

    pub fn umodel_node_key(doc: &uxml::Doc, idx: usize) -> String {
        umodel_core::node_key(doc, idx)
    }
}
