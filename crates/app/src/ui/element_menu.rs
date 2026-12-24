use std::rc::Rc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;

use crate::application::contracts::OutlineKind;
use crate::application::model_core::ModelFormat;
use crate::application::model_editing::ElementAction;
use crate::application::model_layout::{QModelRowKind as QRowKind, UModelRowKind as URowKind};

/// Semantic element type used only to choose the right-click menu draft.
/// Menu entries dispatch model editing commands through `ElementMenuAction`.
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
    Command(&'static str, ElementMenuAction),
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
        use ElementMenuEntry::{Command, DangerCommand, Disabled, Separator};

        match self {
            Self::QModelModel => &[
                Command("New Package", Execute(ElementAction::AddPackage)),
                Command("New Directory", Execute(ElementAction::AddDirectory)),
                Command("New File", Execute(ElementAction::AddFile)),
            ],
            Self::QModelPackage => &[
                Command("New Package", Execute(ElementAction::AddPackage)),
                Command("New Class", Execute(ElementAction::AddClass)),
                Command("New Attribute", Execute(ElementAction::AddAttribute)),
                Command("New Operation", Execute(ElementAction::AddOperation)),
                Separator,
                DangerCommand("Delete Package", Execute(ElementAction::Delete)),
            ],
            Self::QModelDirectory | Self::QModelFile => &[
                Command("Rename", RenamePath),
                DangerCommand("Delete", Execute(ElementAction::Delete)),
            ],
            Self::QModelClass => &[
                Command("New Attribute", Execute(ElementAction::AddAttribute)),
                Command("New Operation", Execute(ElementAction::AddOperation)),
                Command("New Statechart", Execute(ElementAction::AddStatechart)),
                Separator,
                DangerCommand("Delete Class", Execute(ElementAction::Delete)),
            ],
            Self::QModelClassWithStatechart => &[
                Command("New Attribute", Execute(ElementAction::AddAttribute)),
                Command("New Operation", Execute(ElementAction::AddOperation)),
                Disabled("New Statechart"),
                Separator,
                DangerCommand("Delete Class", Execute(ElementAction::Delete)),
            ],
            Self::QModelStatechart => &[DangerCommand(
                "Delete Statechart",
                Execute(ElementAction::Delete),
            )],
            Self::QModelAttribute => &[DangerCommand("Delete", Execute(ElementAction::Delete))],
            Self::QModelOperation => &[DangerCommand("Delete", Execute(ElementAction::Delete))],
            Self::QModelState => &[
                Command("New Substate", Execute(ElementAction::AddState)),
                Command("New Peer State", Execute(ElementAction::AddPeerState)),
                Command("New Transition", Execute(ElementAction::AddTransition)),
                Separator,
                DangerCommand("Delete State", Execute(ElementAction::Delete)),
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
                Command("New Package", Execute(ElementAction::AddPackage)),
                Command("New Subsystem", Execute(ElementAction::AddSubsystem)),
                Command("New Component", Execute(ElementAction::AddComponent)),
                Command("New Interface", Execute(ElementAction::AddInterface)),
                Command("New Dependency", Execute(ElementAction::AddDependency)),
                Separator,
                DangerCommand("Delete Package", Execute(ElementAction::Delete)),
            ],
            Self::UModelSubsystem => &[
                Command("New Subsystem", Execute(ElementAction::AddSubsystem)),
                Command("New Component", Execute(ElementAction::AddComponent)),
                Command("New Interface", Execute(ElementAction::AddInterface)),
                Command("New Dependency", Execute(ElementAction::AddDependency)),
                Command("New Realize", Execute(ElementAction::AddRealize)),
                Separator,
                DangerCommand("Delete Subsystem", Execute(ElementAction::Delete)),
            ],
            Self::UModelComponent => &[
                Command("New Interface", Execute(ElementAction::AddInterface)),
                Command("New Dependency", Execute(ElementAction::AddDependency)),
                Command("New Realize", Execute(ElementAction::AddRealize)),
                Separator,
                DangerCommand("Delete Component", Execute(ElementAction::Delete)),
            ],
            Self::UModelInterface => &[
                Command("New Attribute", Execute(ElementAction::AddAttribute)),
                Command("New Operation", Execute(ElementAction::AddOperation)),
                Command("New Dependency", Execute(ElementAction::AddDependency)),
                Separator,
                DangerCommand("Delete Interface", Execute(ElementAction::Delete)),
            ],
            Self::UModelAttribute => &[DangerCommand(
                "Delete Attribute",
                Execute(ElementAction::Delete),
            )],
            Self::UModelOperation => &[DangerCommand(
                "Delete Operation",
                Execute(ElementAction::Delete),
            )],
            Self::UModelDependency => &[DangerCommand(
                "Delete Dependency",
                Execute(ElementAction::Delete),
            )],
            Self::UModelRealize => &[DangerCommand(
                "Delete Realize",
                Execute(ElementAction::Delete),
            )],
            Self::Unknown => &[Disabled("No actions available")],
        }
    }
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
            ElementMenuEntry::Command(label, action) => {
                let handler = handler.clone();
                let action = *action;
                menu.item(PopupMenuItem::new(*label).on_click(move |_, window, cx| {
                    handler(action, window, cx);
                }))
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
            ElementMenuKind::UModelAttribute,
            ElementMenuKind::UModelOperation,
            ElementMenuKind::UModelDependency,
            ElementMenuKind::UModelRealize,
        ] {
            assert!(
                !kind
                    .entries()
                    .iter()
                    .any(|entry| matches!(entry, ElementMenuEntry::Command(label, ElementMenuAction::Execute(_)) if label.starts_with("Edit "))),
                "inspector-edited fields must not appear as render menu actions"
            );
        }

        assert!(ElementMenuKind::QModelPackage.entries().contains(&Command(
            "New Class",
            ElementMenuAction::Execute(ElementAction::AddClass)
        )));
        assert!(ElementMenuKind::QModelPackage.entries().contains(&Command(
            "New Attribute",
            ElementMenuAction::Execute(ElementAction::AddAttribute)
        )));
        assert!(ElementMenuKind::QModelPackage.entries().contains(&Command(
            "New Operation",
            ElementMenuAction::Execute(ElementAction::AddOperation)
        )));
        assert!(
            ElementMenuKind::QModelPackage
                .entries()
                .contains(&DangerCommand(
                    "Delete Package",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ))
        );
        assert!(ElementMenuKind::QModelClass.entries().contains(&Command(
            "New Statechart",
            ElementMenuAction::Execute(ElementAction::AddStatechart)
        )));
        assert!(
            ElementMenuKind::QModelClass
                .entries()
                .contains(&DangerCommand(
                    "Delete Class",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ))
        );
        assert!(ElementMenuKind::QModelState.entries().contains(&Command(
            "New Substate",
            ElementMenuAction::Execute(ElementAction::AddState)
        )));
        assert!(ElementMenuKind::QModelState.entries().contains(&Command(
            "New Peer State",
            ElementMenuAction::Execute(ElementAction::AddPeerState)
        )));
        assert!(ElementMenuKind::QModelState.entries().contains(&Command(
            "New Transition",
            ElementMenuAction::Execute(ElementAction::AddTransition)
        )));
        assert!(
            ElementMenuKind::QModelState
                .entries()
                .contains(&DangerCommand(
                    "Delete State",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ))
        );
        assert!(ElementMenuKind::UModelPackage.entries().contains(&Command(
            "New Package",
            ElementMenuAction::Execute(ElementAction::AddPackage)
        )));
        assert!(ElementMenuKind::UModelPackage.entries().contains(&Command(
            "New Subsystem",
            ElementMenuAction::Execute(ElementAction::AddSubsystem)
        )));
        assert!(ElementMenuKind::UModelPackage.entries().contains(&Command(
            "New Component",
            ElementMenuAction::Execute(ElementAction::AddComponent)
        )));
        assert!(ElementMenuKind::UModelPackage.entries().contains(&Command(
            "New Interface",
            ElementMenuAction::Execute(ElementAction::AddInterface)
        )));
        for kind in [
            ElementMenuKind::UModelPackage,
            ElementMenuKind::UModelSubsystem,
            ElementMenuKind::UModelComponent,
            ElementMenuKind::UModelInterface,
        ] {
            assert!(kind.entries().contains(&Command(
                "New Dependency",
                ElementMenuAction::Execute(ElementAction::AddDependency)
            )));
        }
        for kind in [
            ElementMenuKind::UModelSubsystem,
            ElementMenuKind::UModelComponent,
        ] {
            assert!(kind.entries().contains(&Command(
                "New Realize",
                ElementMenuAction::Execute(ElementAction::AddRealize)
            )));
        }
        for kind in [
            ElementMenuKind::UModelPackage,
            ElementMenuKind::UModelInterface,
        ] {
            assert!(!kind.entries().contains(&Command(
                "New Realize",
                ElementMenuAction::Execute(ElementAction::AddRealize)
            )));
        }
        assert!(
            ElementMenuKind::UModelPackage
                .entries()
                .contains(&DangerCommand(
                    "Delete Package",
                    ElementMenuAction::Execute(ElementAction::Delete)
                ))
        );
        for kind in [
            ElementMenuKind::UModelSubsystem,
            ElementMenuKind::UModelComponent,
            ElementMenuKind::UModelInterface,
        ] {
            assert!(kind.entries().iter().any(|entry| matches!(
                entry,
                ElementMenuEntry::DangerCommand(
                    _,
                    ElementMenuAction::Execute(ElementAction::Delete)
                )
            )));
        }
        for kind in [
            ElementMenuKind::UModelAttribute,
            ElementMenuKind::UModelOperation,
            ElementMenuKind::UModelDependency,
            ElementMenuKind::UModelRealize,
        ] {
            assert!(kind.entries().iter().all(|entry| matches!(
                entry,
                ElementMenuEntry::DangerCommand(
                    _,
                    ElementMenuAction::Execute(ElementAction::Delete)
                )
            )));
        }
    }
}
