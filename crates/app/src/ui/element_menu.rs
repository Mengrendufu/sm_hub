use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use qmodel_core::layout::RowKind as QRowKind;
use umodel_core::layout::RowKind as URowKind;

use crate::application::document_session::OutlineKind;
use crate::application::model_core::ModelFormat;

/// Semantic element type used only to choose the right-click menu draft.
/// Menu entries are display-only until the model editing command layer lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementMenuKind {
    QModelPackage,
    QModelClass,
    QModelStatechart,
    QModelAttribute,
    QModelOperation,
    QModelState,
    QModelEntry,
    QModelExit,
    QModelInitial,
    QModelHistory,
    QModelTransition,
    QModelBranch,
    UModelPackage,
    UModelSubsystem,
    UModelComponent,
    UModelInterface,
    UModelAttribute,
    UModelOperation,
    UModelDependency,
    UModelRealize,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementMenuEntry {
    Action(&'static str),
    Danger(&'static str),
    Disabled(&'static str),
    Separator,
}

impl ElementMenuKind {
    pub fn from_outline(format: Option<ModelFormat>, kind: OutlineKind) -> Self {
        match (format, kind) {
            (Some(ModelFormat::QModel), OutlineKind::Package) => Self::QModelPackage,
            (Some(ModelFormat::QModel), OutlineKind::Class) => Self::QModelClass,
            (Some(ModelFormat::QModel), OutlineKind::Statechart) => Self::QModelStatechart,
            (Some(ModelFormat::QModel), OutlineKind::Attribute) => Self::QModelAttribute,
            (Some(ModelFormat::QModel), OutlineKind::Operation) => Self::QModelOperation,
            (Some(ModelFormat::UModel), OutlineKind::Package) => Self::UModelPackage,
            (Some(ModelFormat::UModel), OutlineKind::Subsystem) => Self::UModelSubsystem,
            (Some(ModelFormat::UModel), OutlineKind::Component) => Self::UModelComponent,
            (Some(ModelFormat::UModel), OutlineKind::Interface) => Self::UModelInterface,
            (Some(ModelFormat::UModel), OutlineKind::Attribute) => Self::UModelAttribute,
            (Some(ModelFormat::UModel), OutlineKind::Operation) => Self::UModelOperation,
            _ => Self::Unknown,
        }
    }

    pub fn from_qrow(kind: QRowKind) -> Self {
        match kind {
            QRowKind::Package => Self::QModelPackage,
            QRowKind::Class => Self::QModelClass,
            QRowKind::Attribute => Self::QModelAttribute,
            QRowKind::Operation => Self::QModelOperation,
            QRowKind::Statechart => Self::QModelStatechart,
            QRowKind::State => Self::QModelState,
            QRowKind::Entry => Self::QModelEntry,
            QRowKind::Exit => Self::QModelExit,
            QRowKind::Initial => Self::QModelInitial,
            QRowKind::History => Self::QModelHistory,
            QRowKind::Tran => Self::QModelTransition,
            QRowKind::Branch => Self::QModelBranch,
            _ => Self::Unknown,
        }
    }

    pub fn from_urow(kind: URowKind) -> Self {
        match kind {
            URowKind::Package => Self::UModelPackage,
            URowKind::Subsystem => Self::UModelSubsystem,
            URowKind::Component => Self::UModelComponent,
            URowKind::Interface => Self::UModelInterface,
            URowKind::Attribute => Self::UModelAttribute,
            URowKind::Operation => Self::UModelOperation,
            URowKind::Dependency => Self::UModelDependency,
            URowKind::Realize => Self::UModelRealize,
        }
    }

    pub fn entries(self) -> &'static [ElementMenuEntry] {
        use ElementMenuEntry::{Action, Danger, Disabled, Separator};

        match self {
            Self::QModelPackage => &[
                Action("New Package"),
                Action("New Class"),
                Separator,
                Danger("Delete Package"),
            ],
            Self::QModelClass => &[
                Action("New Attribute"),
                Action("New Operation"),
                Action("New Statechart"),
                Separator,
                Danger("Delete Class"),
            ],
            Self::QModelStatechart => &[
                Action("New State"),
                Action("Edit Event Type"),
                Separator,
                Danger("Delete Statechart"),
            ],
            Self::QModelAttribute => &[Action("Edit Attribute"), Danger("Delete")],
            Self::QModelOperation => &[Action("Edit Operation"), Danger("Delete")],
            Self::QModelState => &[
                Action("New Substate"),
                Action("New Transition"),
                Separator,
                Danger("Delete State"),
            ],
            Self::QModelEntry => &[Action("Edit Entry Action"), Danger("Delete Entry Action")],
            Self::QModelExit => &[Action("Edit Exit Action"), Danger("Delete Exit Action")],
            Self::QModelInitial => &[Action("Edit Initial Target"), Danger("Delete Initial")],
            Self::QModelHistory => &[Action("Edit History Target"), Danger("Delete History")],
            Self::QModelTransition => &[
                Action("Edit Transition"),
                Action("Add Choice Branch"),
                Separator,
                Danger("Delete Transition"),
            ],
            Self::QModelBranch => &[Action("Edit Branch"), Danger("Delete Branch")],
            Self::UModelPackage => &[
                Action("New Package"),
                Action("New Subsystem"),
                Action("New Component"),
                Action("New Interface"),
                Separator,
                Danger("Delete Package"),
            ],
            Self::UModelSubsystem => &[
                Action("New Subsystem"),
                Action("New Component"),
                Action("New Interface"),
                Separator,
                Danger("Delete Subsystem"),
            ],
            Self::UModelComponent => &[
                Action("New Interface"),
                Separator,
                Danger("Delete Component"),
            ],
            Self::UModelInterface => &[
                Action("New Attribute"),
                Action("New Operation"),
                Separator,
                Danger("Delete Interface"),
            ],
            Self::UModelAttribute => &[Action("Edit Attribute"), Danger("Delete Attribute")],
            Self::UModelOperation => &[Action("Edit Operation"), Danger("Delete Operation")],
            Self::UModelDependency => &[Action("Edit Dependency"), Danger("Delete Dependency")],
            Self::UModelRealize => &[Action("Edit Realize"), Danger("Delete Realize")],
            Self::Unknown => &[Disabled("No actions available")],
        }
    }
}

/// Applies the display-only draft entries for `kind` to a popup menu.
pub fn build(menu: PopupMenu, kind: ElementMenuKind) -> PopupMenu {
    let mut menu = menu;
    for entry in kind.entries() {
        menu = match entry {
            ElementMenuEntry::Action(label) => {
                menu.item(PopupMenuItem::new(*label).on_click(|_, _, _| {}))
            }
            ElementMenuEntry::Danger(label) => {
                menu.item(PopupMenuItem::new(*label).danger().on_click(|_, _, _| {}))
            }
            ElementMenuEntry::Disabled(label) => {
                menu.item(PopupMenuItem::new(*label).disabled(true))
            }
            ElementMenuEntry::Separator => menu.item(PopupMenuItem::separator()),
        };
    }
    menu
}
