use std::rc::Rc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;
use qmodel_core::layout::RowKind as QRowKind;
use umodel_core::layout::RowKind as URowKind;

use crate::application::document_session::OutlineKind;
use crate::application::model_core::ModelFormat;
use crate::application::model_editing::ElementAction;

/// Semantic element type used only to choose the right-click menu draft.
/// Menu entries are display-only until the model editing command layer lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementMenuAction {
    Execute(ElementAction),
    RenamePath,
    AddChoiceBranchIfElse,
    AddChoiceBranchElse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementMenuKind {
    QModelModel,
    QModelPackage,
    QModelDirectory,
    QModelFile,
    QModelClass,
    QModelClassWithStatechart,
    QModelStatechart,
    QModelAttribute,
    QModelOperation,
    QModelState,
    QModelEntry,
    QModelExit,
    QModelInitial,
    QModelHistory,
    QModelTransition { else_enabled: bool },
    QModelTransitionExternal,
    QModelBranch { else_enabled: bool },
    QModelBranchExternal,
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
    Command(&'static str, ElementMenuAction),
    Danger(&'static str),
    DangerCommand(&'static str, ElementMenuAction),
    Disabled(&'static str),
    Separator,
}

impl ElementMenuKind {
    pub fn from_outline(
        format: Option<ModelFormat>,
        kind: OutlineKind,
        has_statechart: bool,
    ) -> Self {
        match (format, kind) {
            (Some(ModelFormat::QModel), OutlineKind::Model) => Self::QModelModel,
            (Some(ModelFormat::QModel), OutlineKind::Package) => Self::QModelPackage,
            (Some(ModelFormat::QModel), OutlineKind::Directory) => Self::QModelDirectory,
            (Some(ModelFormat::QModel), OutlineKind::File) => Self::QModelFile,
            (Some(ModelFormat::QModel), OutlineKind::Class) if has_statechart => {
                Self::QModelClassWithStatechart
            }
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
            QRowKind::Tran => Self::QModelTransition {
                else_enabled: false,
            },
            QRowKind::Branch => Self::QModelBranch {
                else_enabled: false,
            },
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
        use ElementMenuAction::{AddChoiceBranchElse, AddChoiceBranchIfElse, Execute, RenamePath};
        use ElementMenuEntry::{Action, Command, Danger, DangerCommand, Disabled, Separator};

        match self {
            Self::QModelModel => &[
                Command("New Package", Execute(ElementAction::AddPackage)),
                Command("New Directory", Execute(ElementAction::AddDirectory)),
                Command("New File", Execute(ElementAction::AddFile)),
            ],
            Self::QModelPackage => &[
                Command("New Package", Execute(ElementAction::AddPackage)),
                Action("New Class"),
                Action("New Attribute"),
                Action("New Operation"),
                Separator,
                Danger("Delete Package"),
            ],
            Self::QModelDirectory | Self::QModelFile => &[
                Command("Rename", RenamePath),
                DangerCommand("Delete", Execute(ElementAction::Delete)),
            ],
            Self::QModelClass => &[
                Action("New Attribute"),
                Action("New Operation"),
                Action("New Statechart"),
                Separator,
                Danger("Delete Class"),
            ],
            Self::QModelClassWithStatechart => &[
                Action("New Attribute"),
                Action("New Operation"),
                Disabled("New Statechart"),
                Separator,
                Danger("Delete Class"),
            ],
            Self::QModelStatechart => &[DangerCommand(
                "Delete Statechart",
                Execute(ElementAction::Delete),
            )],
            Self::QModelAttribute => &[DangerCommand("Delete", Execute(ElementAction::Delete))],
            Self::QModelOperation => &[DangerCommand("Delete", Execute(ElementAction::Delete))],
            Self::QModelState => &[
                Action("New Substate"),
                Command("New Peer State", Execute(ElementAction::AddPeerState)),
                Action("New Transition"),
                Separator,
                Danger("Delete State"),
            ],
            Self::QModelEntry | Self::QModelExit => &[],
            Self::QModelInitial => &[DangerCommand("Delete", Execute(ElementAction::Delete))],
            Self::QModelHistory => &[DangerCommand(
                "Delete History",
                Execute(ElementAction::Delete),
            )],
            Self::QModelTransition { else_enabled: true } => &[
                Command("Add Choice Branch [if/else-if]", AddChoiceBranchIfElse),
                Command("Add Choice Branch [else]", AddChoiceBranchElse),
                Separator,
                DangerCommand("Delete Transition", Execute(ElementAction::Delete)),
            ],
            Self::QModelTransition {
                else_enabled: false,
            } => &[
                Command("Add Choice Branch [if/else-if]", AddChoiceBranchIfElse),
                Disabled("Add Choice Branch [else]"),
                Separator,
                DangerCommand("Delete Transition", Execute(ElementAction::Delete)),
            ],
            Self::QModelTransitionExternal => &[
                Disabled("Add Choice Branch [if/else-if]"),
                Disabled("Add Choice Branch [else]"),
                Separator,
                DangerCommand("Delete Transition", Execute(ElementAction::Delete)),
            ],
            Self::QModelBranch { else_enabled: true } => &[
                Command("Add Choice Branch [if/else-if]", AddChoiceBranchIfElse),
                Command("Add Choice Branch [else]", AddChoiceBranchElse),
                Separator,
                DangerCommand("Delete Branch", Execute(ElementAction::Delete)),
            ],
            Self::QModelBranch {
                else_enabled: false,
            } => &[
                Command("Add Choice Branch [if/else-if]", AddChoiceBranchIfElse),
                Disabled("Add Choice Branch [else]"),
                Separator,
                DangerCommand("Delete Branch", Execute(ElementAction::Delete)),
            ],
            Self::QModelBranchExternal => &[
                Disabled("Add Choice Branch [if/else-if]"),
                Disabled("Add Choice Branch [else]"),
                Separator,
                DangerCommand("Delete Branch", Execute(ElementAction::Delete)),
            ],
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

/// Applies the menu entries for `kind` to a popup menu without executing commands.
pub fn build(menu: PopupMenu, kind: ElementMenuKind) -> PopupMenu {
    build_with(menu, kind, |_, _, _| {})
}

/// Applies the menu entries for `kind`; `handler` receives executed menu actions.
pub fn build_with<F>(menu: PopupMenu, kind: ElementMenuKind, handler: F) -> PopupMenu
where
    F: Fn(ElementMenuAction, &mut Window, &mut App) + 'static,
{
    let handler: Rc<dyn Fn(ElementMenuAction, &mut Window, &mut App)> = Rc::new(handler);
    let mut menu = menu;
    for entry in kind.entries() {
        menu = match entry {
            ElementMenuEntry::Action(label) => {
                menu.item(PopupMenuItem::new(*label).on_click(|_, _, _| {}))
            }
            ElementMenuEntry::Command(label, action) => {
                let handler = handler.clone();
                let action = *action;
                menu.item(PopupMenuItem::new(*label).on_click(move |_, window, cx| {
                    handler(action, window, cx);
                }))
            }
            ElementMenuEntry::Danger(label) => {
                menu.item(PopupMenuItem::new(*label).danger().on_click(|_, _, _| {}))
            }
            ElementMenuEntry::DangerCommand(label, action) => {
                let handler = handler.clone();
                let action = *action;
                menu.item(
                    PopupMenuItem::new(*label)
                        .danger()
                        .on_click(move |_, window, cx| {
                            handler(action, window, cx);
                        }),
                )
            }
            ElementMenuEntry::Disabled(label) => {
                menu.item(PopupMenuItem::new(*label).disabled(true))
            }
            ElementMenuEntry::Separator => menu.item(PopupMenuItem::separator()),
        };
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::{ElementMenuAction, ElementMenuEntry, ElementMenuKind};
    use crate::application::model_editing::ElementAction;

    #[test]
    fn qmodel_context_entries_follow_requested_edit_rules() {
        use ElementMenuEntry::{Command, DangerCommand, Disabled};

        assert!(ElementMenuKind::QModelModel.entries().contains(&Command(
            "New Directory",
            ElementMenuAction::Execute(ElementAction::AddDirectory)
        )));
        assert_eq!(
            ElementMenuKind::QModelAttribute.entries(),
            &[DangerCommand(
                "Delete",
                ElementMenuAction::Execute(ElementAction::Delete)
            )]
        );
        assert_eq!(
            ElementMenuKind::QModelOperation.entries(),
            &[DangerCommand(
                "Delete",
                ElementMenuAction::Execute(ElementAction::Delete)
            )]
        );
        assert_eq!(
            ElementMenuKind::QModelStatechart.entries(),
            &[DangerCommand(
                "Delete Statechart",
                ElementMenuAction::Execute(ElementAction::Delete)
            )]
        );
        assert_eq!(
            ElementMenuKind::QModelInitial.entries(),
            &[DangerCommand(
                "Delete",
                ElementMenuAction::Execute(ElementAction::Delete)
            )]
        );
        assert_eq!(
            ElementMenuKind::QModelHistory.entries(),
            &[DangerCommand(
                "Delete History",
                ElementMenuAction::Execute(ElementAction::Delete)
            )]
        );
        assert!(
            ElementMenuKind::QModelDirectory
                .entries()
                .contains(&Command("Rename", ElementMenuAction::RenamePath))
        );
        assert!(
            ElementMenuKind::QModelDirectory
                .entries()
                .contains(&DangerCommand(
                    "Delete",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ))
        );
        assert!(
            ElementMenuKind::QModelClassWithStatechart
                .entries()
                .contains(&Disabled("New Statechart"))
        );
        assert!(ElementMenuKind::QModelEntry.entries().is_empty());
        assert!(ElementMenuKind::QModelExit.entries().is_empty());
        assert_eq!(
            ElementMenuKind::QModelTransition { else_enabled: true }.entries(),
            &[
                Command(
                    "Add Choice Branch [if/else-if]",
                    ElementMenuAction::AddChoiceBranchIfElse
                ),
                Command(
                    "Add Choice Branch [else]",
                    ElementMenuAction::AddChoiceBranchElse
                ),
                ElementMenuEntry::Separator,
                DangerCommand(
                    "Delete Transition",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ),
            ]
        );
        assert_eq!(
            ElementMenuKind::QModelTransition {
                else_enabled: false
            }
            .entries(),
            &[
                Command(
                    "Add Choice Branch [if/else-if]",
                    ElementMenuAction::AddChoiceBranchIfElse
                ),
                Disabled("Add Choice Branch [else]"),
                ElementMenuEntry::Separator,
                DangerCommand(
                    "Delete Transition",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ),
            ]
        );
        assert_eq!(
            ElementMenuKind::QModelTransitionExternal.entries(),
            &[
                Disabled("Add Choice Branch [if/else-if]"),
                Disabled("Add Choice Branch [else]"),
                ElementMenuEntry::Separator,
                DangerCommand(
                    "Delete Transition",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ),
            ]
        );
        assert_eq!(
            ElementMenuKind::QModelBranch { else_enabled: true }.entries(),
            &[
                Command(
                    "Add Choice Branch [if/else-if]",
                    ElementMenuAction::AddChoiceBranchIfElse
                ),
                Command(
                    "Add Choice Branch [else]",
                    ElementMenuAction::AddChoiceBranchElse
                ),
                ElementMenuEntry::Separator,
                DangerCommand(
                    "Delete Branch",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ),
            ]
        );
        assert_eq!(
            ElementMenuKind::QModelBranch {
                else_enabled: false
            }
            .entries(),
            &[
                Command(
                    "Add Choice Branch [if/else-if]",
                    ElementMenuAction::AddChoiceBranchIfElse
                ),
                Disabled("Add Choice Branch [else]"),
                ElementMenuEntry::Separator,
                DangerCommand(
                    "Delete Branch",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ),
            ]
        );
        assert_eq!(
            ElementMenuKind::QModelBranchExternal.entries(),
            &[
                Disabled("Add Choice Branch [if/else-if]"),
                Disabled("Add Choice Branch [else]"),
                ElementMenuEntry::Separator,
                DangerCommand(
                    "Delete Branch",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ),
            ]
        );
        for kind in [
            ElementMenuKind::QModelHistory,
            ElementMenuKind::QModelTransition {
                else_enabled: false,
            },
            ElementMenuKind::QModelTransition { else_enabled: true },
            ElementMenuKind::QModelTransitionExternal,
            ElementMenuKind::QModelBranch {
                else_enabled: false,
            },
            ElementMenuKind::QModelBranch { else_enabled: true },
            ElementMenuKind::QModelBranchExternal,
        ] {
            assert!(
                !kind
                    .entries()
                    .iter()
                    .any(|entry| matches!(entry, ElementMenuEntry::Action(label) if label.starts_with("Edit "))),
                "HSM inspector-edited fields must not appear as render menu actions"
            );
        }
    }
}
