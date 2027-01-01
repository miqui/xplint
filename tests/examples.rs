//! Lints the shipped `examples/` tree and asserts the findings documented in examples/README.md.

use std::path::Path;
use xplint::loader::load_tree;
use xplint::rules::Engine;
use xplint::run::{lint_corpus, load_config, LoadedConfig};

/// (file relative to `examples/`, line, severity, rule)
type Finding = (String, usize, String, String);

fn findings(config: Option<&LoadedConfig>) -> Vec<Finding> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let corpus = load_tree(&root).unwrap();
    lint_corpus(Engine::with_core(), config, &corpus)
        .unwrap()
        .into_iter()
        .map(|d| {
            let rel = d.file.strip_prefix(&root).unwrap().display().to_string();
            (rel, d.line, d.severity.to_string(), d.rule)
        })
        .collect()
}

#[test]
fn examples_produce_exactly_the_documented_findings() {
    let got = findings(None);
    let want = [
        (
            "violations/missing-deletion-policy/composition.yaml",
            22,
            "warning",
            "composition-missing-deletion-policy",
        ),
        (
            "violations/missing-function/composition.yaml",
            20,
            "error",
            "composition-missing-function",
        ),
        (
            "violations/patch-path-not-in-xrd/database.yaml",
            56,
            "error",
            "patch-path-not-in-xrd",
        ),
        (
            "violations/patch-path-not-in-xrd/database.yaml",
            60,
            "error",
            "patch-path-not-in-xrd",
        ),
    ]
    .map(|(f, l, s, r)| (f.to_string(), l, s.to_string(), r.to_string()));
    assert_eq!(got, want);
    // Nothing is reported for the clean set.
    assert!(got.iter().all(|g| !g.0.starts_with("clean/")));
}

/// With the rule that is off by default turned on, its example is reported too, and
/// the clean set still is not (one of its files needs its inline ignore for that).
#[test]
fn the_example_config_adds_exactly_one_finding() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/violations/required-without-default");
    let config = load_config(None, &dir).unwrap();
    assert!(config.is_some(), "the example has no .xplint.yaml");
    let mut got = findings(config.as_ref());
    let extra = got.pop().unwrap();
    assert_eq!(got, findings(None));
    assert_eq!(
        extra,
        (
            "violations/required-without-default/xrd.yaml".to_string(),
            22,
            "warning".to_string(),
            "xrd-required-without-default".to_string(),
        )
    );
}
