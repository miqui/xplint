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
/// The rule runs even if it is off by default.
fn lint(file: &str, rule: &str) -> Vec<Diagnostic> {
    let corpus = load_tree(&fixture(file)).unwrap();
    let mut engine = Engine::with_core();
    engine.enable_rule(rule);
    engine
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
fn only_xrd_required_without_default_is_off_by_default() {
    let off: Vec<&str> = Engine::with_core()
        .rules()
        .filter(|r| !r.on_by_default())
        .map(|r| r.id())
        .collect();
    assert_eq!(off, ["xrd-required-without-default"]);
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

/// (path, message) of one rule's findings, in report order.
fn findings(file: &str, rule: &str) -> Vec<(String, String)> {
    lint(file, rule)
        .into_iter()
        .map(|d| (d.path, d.message))
        .collect()
}

fn assert_findings(file: &str, rule: &str, want: &[(&str, &str)]) {
    let got = findings(file, rule);
    assert_eq!(got.len(), want.len(), "{file}: {got:#?}");
    for ((path, message), (want_path, want_text)) in got.iter().zip(want) {
        assert_eq!(path, want_path, "{file}: {message}");
        assert!(message.contains(want_text), "{file}: {message}");
    }
}

#[test]
fn deletion_policy_ignores_resources_that_are_not_managed_resources() {
    assert_findings(
        "composition-missing-deletion-policy.not-managed.pass.yaml",
        "composition-missing-deletion-policy",
        &[],
    );
}

#[test]
fn deletion_policy_may_come_from_a_patch() {
    assert_findings(
        "composition-missing-deletion-policy.patched.pass.yaml",
        "composition-missing-deletion-policy",
        &[],
    );
}

#[test]
fn deletion_policy_still_flags_managed_resources_without_one() {
    assert_findings(
        "composition-missing-deletion-policy.still-missing.fail.yaml",
        "composition-missing-deletion-policy",
        &[
            (
                "spec.pipeline[0].input.resources[0].base.spec",
                "'other-patch' sets neither",
            ),
            (
                "spec.pipeline[0].input.resources[1].base",
                "'empty-base' sets neither",
            ),
            (
                "spec.pipeline[0].input.resources[2].base.spec",
                "'other-provider' sets neither",
            ),
            (
                "spec.pipeline[0].input.resources[3].base.spec",
                "'null-policy' sets neither",
            ),
        ],
    );
}

#[test]
fn deletion_policy_does_not_exist_on_namespaced_managed_resources() {
    assert_findings(
        "composition-missing-deletion-policy.namespaced.fail.yaml",
        "composition-missing-deletion-policy",
        &[
            (
                "spec.pipeline[0].input.resources[1].base.spec.deletionPolicy",
                "'in-base' has no deletionPolicy field",
            ),
            (
                "spec.pipeline[0].input.resources[2].patches[0]",
                "'in-patch' has no deletionPolicy field",
            ),
            (
                "spec.pipeline[0].input.resources[3].base.spec",
                "'neither' does not set managementPolicies",
            ),
        ],
    );
}

#[test]
fn patch_path_reserved_fields_depend_on_the_xrd_scope() {
    let r = "patch-path-not-in-xrd";
    assert_findings("patch-path-not-in-xrd.legacy-reserved.pass.yaml", r, &[]);
    let p = |n: usize| format!("spec.pipeline[0].input.resources[0].patches[{n}].fromFieldPath");
    assert_findings(
        "patch-path-not-in-xrd.legacy-reserved-on-v2.fail.yaml",
        r,
        &[
            (&p(0), "'spec.claimRef.namespace'"),
            (&p(1), "only legacy (v1) composite resources have it"),
            (&p(2), "'status.connectionDetails.lastPublishedTime'"),
        ],
    );
    assert_findings(
        "patch-path-not-in-xrd.v2-reserved-on-v1.fail.yaml",
        r,
        &[
            (&p(0), "only v2 composite resources have it"),
            (&p(1), "'status.crossplane.deletionPolicy'"),
        ],
    );
}

#[test]
fn patch_path_checks_environment_patches() {
    let r = "patch-path-not-in-xrd";
    assert_findings("patch-path-not-in-xrd.environment.pass.yaml", r, &[]);
    assert_findings(
        "patch-path-not-in-xrd.environment.fail.yaml",
        r,
        &[
            (
                "spec.pipeline[0].input.environment.patches[0].fromFieldPath",
                "'spec.sizee'",
            ),
            (
                "spec.pipeline[0].input.environment.patches[1].toFieldPath",
                "'status.arnn'",
            ),
        ],
    );
}

#[test]
fn patch_path_uses_from_field_path_when_to_field_path_is_omitted() {
    let r = "patch-path-not-in-xrd";
    assert_findings("patch-path-not-in-xrd.default-to-path.pass.yaml", r, &[]);
    assert_findings(
        "patch-path-not-in-xrd.default-to-path.fail.yaml",
        r,
        &[(
            "spec.pipeline[0].input.resources[0].patches[0].fromFieldPath",
            "'status.atProvider.arn'",
        )],
    );
}

#[test]
fn patch_path_flags_malformed_paths() {
    let p = |n: usize| format!("spec.pipeline[0].input.resources[0].patches[{n}].fromFieldPath");
    assert_findings(
        "patch-path-not-in-xrd.malformed.fail.yaml",
        "patch-path-not-in-xrd",
        &[
            (&p(0), "'spec..size' is not a valid field path"),
            (&p(1), "'spec.size[' is not a valid field path"),
            (&p(2), "'spec.size.' is not a valid field path"),
        ],
    );
}

#[test]
fn patch_path_flags_a_version_the_xrd_does_not_define() {
    assert_findings(
        "patch-path-not-in-xrd.unknown-version.fail.yaml",
        "patch-path-not-in-xrd",
        &[("spec.compositeTypeRef.apiVersion", "'v1beta1'")],
    );
}

#[test]
fn composition_missing_function_flags_step_with_both_references() {
    assert_findings(
        "composition-missing-function.both-refs.fail.yaml",
        "composition-missing-function",
        &[("spec.pipeline[0]", "sets both functionRef and function")],
    );
}

#[test]
fn composition_missing_function_requires_a_digest_reference() {
    assert_findings(
        "composition-missing-function.not-a-digest.fail.yaml",
        "composition-missing-function",
        &[
            ("spec.pipeline[0].function", "'by-tag'"),
            ("spec.pipeline[1].function", "'no-registry'"),
        ],
    );
}
