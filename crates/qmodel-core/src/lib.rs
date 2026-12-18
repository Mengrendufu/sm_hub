pub mod check;
pub mod codegen;
pub mod layout;
pub mod ops;
pub mod xml;

pub use check::check;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::fs;

    fn models() -> Vec<(String, String)> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/models");
        let mut out = Vec::new();
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().and_then(|s| s.to_str()) == Some("qmodel") {
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                out.push((name, fs::read_to_string(&p).unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn canonical_roundtrip() {
        for (name, text) in models() {
            let doc = xml::parse(&text).unwrap_or_else(|e| panic!("{}: {}", name, e));
            let out = xml::write(&doc);
            // idempotent for every model
            let doc2 = xml::parse(&out).unwrap();
            assert_eq!(xml::write(&doc2), out, "canonical write not idempotent for {}", name);
            // every shipped model is in canonical form
            assert_eq!(out, text, "canonical roundtrip differs for {}", name);
        }
    }

    #[test]
    fn check_models() {
        for (name, text) in models() {
            let problems = check(&text);
            let errs: Vec<_> = problems.iter().filter(|p| p.sev == xml::Severity::Error).collect();
            assert!(errs.is_empty(), "{}: errors: {:?}", name, errs);
            if name == "pelican-choice.qmodel" {
                // upstream excerpt: pedsFlash is never entered (no initial path in the excerpt)
                let warns: Vec<_> = problems.iter().filter(|p| p.sev == xml::Severity::Warning).collect();
                assert_eq!(warns.len(), 1, "{}: warnings: {:?}", name, warns);
                assert!(warns[0].msg.contains("never entered"));
            } else {
                assert!(problems.is_empty(), "{}: unexpected problems: {:?}", name, problems);
            }
        }
    }

    #[test]
    fn layout_toaster() {
        let text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/models/toaster.qmodel")).unwrap();
        let doc = xml::parse(&text).unwrap();
        let lay = layout::layout(&doc, &HashSet::new(), false, false);
        assert!(lay.rows.len() > 20, "rows: {}", lay.rows.len());
        assert!(!lay.links.is_empty());
        assert!(lay.nets.len() > 0);
        // all links resolved
        assert!(lay.links.iter().all(|l| l.target_row < lay.rows.len()));
        // fold doorClosed
        let key = lay.rows.iter().find(|r| r.parts.first().map(|p| p.text.as_str()) == Some("doorClosed")).map(|r| r.key.clone()).unwrap();
        let mut folded = HashSet::new();
        folded.insert(key);
        let lay2 = layout::layout(&doc, &folded, false, false);
        assert!(lay2.rows.len() < lay.rows.len());
        // link targets still resolve (into folded state rail)
        assert!(!lay2.links.is_empty());
    }
}
