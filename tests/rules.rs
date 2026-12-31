//! Pass/fail fixtures for each core rule, plus engine-level behavior.

use std::path::PathBuf;
use xplint::diagnostic::{Diagnostic, Severity};
use xplint::loader::load_tree;
use xplint::rules::Engine;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/rules")
        .join(name)
}

/// Lint one fixture file (its documents form the whole corpus) and keep one rule's findings.
fn lint(file: &str, rule: &str) -> Vec<Diagnostic> {
    let corpus = load_tree(&fixture(file)).unwrap();
    Engine::with_core()
        .run(&corpus)
        .into_iter()
        .filter(|d| d.rule == rule)
        .collect()
}

fn summary(d: &[Diagnostic]) -> Vec<(usize, Severity, &str)> {
    d.iter()
        .map(|d| (d.line, d.severity, d.path.as_str()))
        .collect()
}

#[test]
fn xrd_required_without_default() {
    let r = "xrd-required-without-default";
    assert!(lint("xrd-required-without-default.pass.yaml", r).is_empty());
    let d = lint("xrd-required-without-default.fail.yaml", r);
    assert_eq!(
        summary(&d),
        [(
            22,
            Severity::Warning,
            "spec.versions[0].schema.openAPIV3Schema.properties.spec.required[1]"
        )]
    );
    assert!(d[0].message.contains("spec.region"));
}

#[test]
fn composition_missing_function() {
    let r = "composition-missing-function";
    assert!(lint("composition-missing-function.pass.yaml", r).is_empty());
    let d = lint("composition-missing-function.fail.yaml", r);
    assert_eq!(
        summary(&d),
        [(20, Severity::Error, "spec.pipeline[0].functionRef.name")]
    );
    assert!(d[0].message.contains("function-not-installed"));
}

#[test]
fn composition_missing_function_is_silent_without_any_function() {
    // The deletion-policy pass fixture has a Composition but no Function documents.
    let d = lint(
        "composition-missing-deletion-policy.pass.yaml",
        "composition-missing-function",
    );
    assert!(d.is_empty());
}

#[test]
fn composition_missing_function_ignores_step_referencing_function_by_oci_digest() {
    // Crossplane >= 2.5: a step may set `function` (an OCI reference by digest) instead of
    // `functionRef`. A Function is loaded, so name lookups are active, but a digest reference
    // has no name to look up and Crossplane installs the package itself.
    let d = lint(
        "composition-missing-function.oci-ref.pass.yaml",
        "composition-missing-function",
    );
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn composition_missing_function_flags_step_with_no_function_reference() {
    // The second step sets neither `functionRef` nor `function`. No Function is loaded, which
    // silences name lookups (first step) but must not silence this.
    let d = lint(
        "composition-missing-function.no-ref.fail.yaml",
        "composition-missing-function",
    );
    assert_eq!(summary(&d), [(18, Severity::Error, "spec.pipeline[1]")]);
    assert!(d[0].message.contains("no-function"));
}

#[test]
fn composition_missing_function_flags_empty_oci_function_reference() {
    // `function: ""` names no package, so it must not get the digest-reference exemption.
    let d = lint(
        "composition-missing-function.empty-oci-ref.fail.yaml",
        "composition-missing-function",
    );
    assert_eq!(
        summary(&d),
        [(12, Severity::Error, "spec.pipeline[0].function")]
    );
    assert!(d[0].message.contains("patch-and-transform"));
}

#[test]
fn composition_missing_deletion_policy() {
    let r = "composition-missing-deletion-policy";
    // pass: one base sets deletionPolicy, the other only managementPolicies.
    assert!(lint("composition-missing-deletion-policy.pass.yaml", r).is_empty());
    let d = lint("composition-missing-deletion-policy.fail.yaml", r);
    assert_eq!(
        summary(&d),
        [(
            22,
            Severity::Warning,
            "spec.pipeline[0].input.resources[0].base.spec"
        )]
    );
}

#[test]
fn patch_path_not_in_xrd() {
    let r = "patch-path-not-in-xrd";
    assert!(lint("patch-path-not-in-xrd.pass.yaml", r).is_empty());
    let d = lint("patch-path-not-in-xrd.fail.yaml", r);
    assert_eq!(
        summary(&d),
        [
            (
                56,
                Severity::Error,
                "spec.pipeline[0].input.resources[0].patches[0].fromFieldPath"
            ),
            (
                60,
                Severity::Error,
                "spec.pipeline[0].input.resources[0].patches[1].toFieldPath"
            ),
        ]
    );
}

#[test]
fn patch_path_allows_fields_reserved_for_crossplane() {
    // `spec.crossplane` and, since Crossplane 2.5, `status.crossplane` are written by Crossplane
    // on the composite resource, so an XRD schema never declares them. The fixture's XRD does
    // declare `status` (with `endpoint` only), so the schema walk alone would reject the path.
    let d = lint(
        "patch-path-not-in-xrd.reserved.pass.yaml",
        "patch-path-not-in-xrd",
    );
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn patch_path_rule_skips_when_xrd_not_loaded() {
    assert!(lint(
        "patch-path-not-in-xrd.skipped.yaml",
        "patch-path-not-in-xrd"
    )
    .is_empty());
}

#[test]
fn engine_output_is_sorted_by_file_then_line() {
    let corpus = load_tree(&fixture("patch-path-not-in-xrd.fail.yaml")).unwrap();
    let d = Engine::with_core().run(&corpus);
    assert!(d
        .windows(2)
        .all(|w| (&w[0].file, w[0].line) <= (&w[1].file, w[1].line)));
}
