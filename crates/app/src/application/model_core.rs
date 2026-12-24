use qmodel_core::xml as qxml;
use umodel_core::xml as uxml;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelFormat {
    QModel,
    UModel,
}

impl ModelFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::QModel => "qmodel",
            Self::UModel => "umodel",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDiagnostic {
    pub severity: DiagnosticSeverity,
    pub line: usize,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelParseError {
    pub line: usize,
    pub message: String,
}

#[derive(Clone, Debug)]
pub enum ParsedModel {
    QModel(qxml::Doc),
    UModel(uxml::Doc),
}

impl ParsedModel {
    pub fn format(&self) -> ModelFormat {
        match self {
            Self::QModel(_) => ModelFormat::QModel,
            Self::UModel(_) => ModelFormat::UModel,
        }
    }

    #[allow(dead_code)]
    pub fn canonical_text(&self) -> String {
        match self {
            Self::QModel(doc) => qxml::write(doc),
            Self::UModel(doc) => uxml::write(doc),
        }
    }
}

/// Pure backend model operations: text in, parsed model / diagnostics /
/// canonical text out. No file, GPUI, or window state is involved.
pub struct ModelCore;

impl ModelCore {
    pub fn parse(format: ModelFormat, text: &str) -> Result<ParsedModel, ModelParseError> {
        match format {
            ModelFormat::QModel => {
                qxml::parse(text)
                    .map(ParsedModel::QModel)
                    .map_err(|error| ModelParseError {
                        line: error.line,
                        message: error.msg,
                    })
            }
            ModelFormat::UModel => {
                uxml::parse(text)
                    .map(ParsedModel::UModel)
                    .map_err(|error| ModelParseError {
                        line: error.line,
                        message: error.msg,
                    })
            }
        }
    }

    pub fn validate(format: ModelFormat, text: &str) -> Vec<ModelDiagnostic> {
        match format {
            ModelFormat::QModel => qmodel_core::check(text)
                .into_iter()
                .map(|problem| ModelDiagnostic {
                    severity: match problem.sev {
                        qxml::Severity::Error => DiagnosticSeverity::Error,
                        qxml::Severity::Warning => DiagnosticSeverity::Warning,
                    },
                    line: problem.line,
                    message: problem.msg,
                })
                .collect(),
            ModelFormat::UModel => umodel_core::check(text)
                .into_iter()
                .map(|problem| ModelDiagnostic {
                    severity: match problem.sev {
                        uxml::Severity::Error => DiagnosticSeverity::Error,
                        uxml::Severity::Warning => DiagnosticSeverity::Warning,
                    },
                    line: problem.line,
                    message: problem.msg,
                })
                .collect(),
        }
    }

    #[allow(dead_code)]
    pub fn canonicalize(format: ModelFormat, text: &str) -> Result<String, ModelParseError> {
        Self::parse(format, text).map(|model| model.canonical_text())
    }
}

#[cfg(test)]
mod tests {
    use super::{DiagnosticSeverity, ModelCore, ModelFormat, ParsedModel};

    const EMPTY_QMODEL: &str = include_str!("../../../../models/sm.qmodel");
    const ARCH_UMODEL: &str = include_str!("../../../../models/arch.umodel");

    const SAMPLE_QMODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle">
<tran trig="START" target="busy"/>
</state>
<state name="busy"/>
</statechart>
</class>
</package>
</model>
"#;

    const DUPLICATE_TRIGGER_QMODEL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model format="qmodel-1" framework="qpc" codegen="Rust">
<package name="Demo">
<class name="Flow">
<statechart evt="FlowEvt">
<initial target="idle"/>
<state name="idle">
<tran trig="GO" target="idle"/>
<tran trig="GO" target="idle"/>
</state>
</statechart>
</class>
</package>
</model>
"#;

    const BAD_UMODEL_REF: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<umodel format="umodel-1">
<package name="P">
<component name="A">
<dependency to="P::Missing" label="calls"/>
</component>
</package>
</umodel>
"#;

    #[test]
    fn qmodel_parse_validate_and_canonicalize() {
        let parsed = ModelCore::parse(ModelFormat::QModel, SAMPLE_QMODEL).expect("parse qmodel");
        assert_eq!(parsed.format(), ModelFormat::QModel);
        assert!(matches!(parsed, ParsedModel::QModel(_)));

        let canonical = ModelCore::canonicalize(ModelFormat::QModel, SAMPLE_QMODEL).unwrap();
        assert_eq!(canonical, parsed.canonical_text());
        assert_eq!(
            ModelCore::canonicalize(ModelFormat::QModel, &canonical).unwrap(),
            canonical
        );
        let diagnostics = ModelCore::validate(ModelFormat::QModel, &canonical);
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.severity != DiagnosticSeverity::Error),
            "{diagnostics:?}"
        );

        let empty = ModelCore::parse(ModelFormat::QModel, EMPTY_QMODEL).unwrap();
        assert_eq!(empty.canonical_text(), EMPTY_QMODEL);
        assert!(ModelCore::validate(ModelFormat::QModel, EMPTY_QMODEL).is_empty());
    }

    #[test]
    fn qmodel_reports_parse_and_semantic_errors() {
        let parse_error = ModelCore::parse(ModelFormat::QModel, "<model").unwrap_err();
        assert_eq!(parse_error.line, 1);
        assert!(!parse_error.message.is_empty());

        let diagnostics = ModelCore::validate(ModelFormat::QModel, DUPLICATE_TRIGGER_QMODEL);
        assert!(
            diagnostics.iter().any(|diagnostic| {
                diagnostic.severity == DiagnosticSeverity::Error
                    && diagnostic.message.contains("appears more than once")
            }),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn umodel_parse_validate_and_canonicalize() {
        let parsed = ModelCore::parse(ModelFormat::UModel, ARCH_UMODEL).expect("parse umodel");
        assert_eq!(parsed.format(), ModelFormat::UModel);
        assert!(matches!(parsed, ParsedModel::UModel(_)));

        let canonical = ModelCore::canonicalize(ModelFormat::UModel, ARCH_UMODEL).unwrap();
        assert_eq!(canonical, ARCH_UMODEL);
        assert_eq!(parsed.canonical_text(), ARCH_UMODEL);
        let diagnostics = ModelCore::validate(ModelFormat::UModel, ARCH_UMODEL);
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.severity != DiagnosticSeverity::Error),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn umodel_rejects_root_level_relation() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<umodel format="umodel-1">
    <package name="P">
        <component name="A"/>
        <component name="B"/>
    </package>
    <dependency to="P::B" label="calls"/>
</umodel>
"#;
        let diagnostics = ModelCore::validate(ModelFormat::UModel, text);
        assert!(
            diagnostics.iter().any(|d| {
                d.severity == DiagnosticSeverity::Error
                    && d.message.contains("<dependency> is not allowed inside <umodel>")
            }),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn umodel_reports_bad_reference_and_parse_errors() {
        let diagnostics = ModelCore::validate(ModelFormat::UModel, BAD_UMODEL_REF);
        assert!(
            diagnostics.iter().any(|diagnostic| {
                diagnostic.severity == DiagnosticSeverity::Error
                    && diagnostic.message.contains("unknown element")
            }),
            "{diagnostics:?}"
        );

        let parse_error = ModelCore::parse(ModelFormat::UModel, "<umodel").unwrap_err();
        assert_eq!(parse_error.line, 1);
        assert!(!parse_error.message.is_empty());
    }
}
