//! `composition-missing-function`: pipeline step references a function that is not loaded.
//!
//! A function is "declared" when a `Function` resource with that `metadata.name`
//! is among the loaded documents. When no `Function` is loaded at all the rule
//! stays silent (like `patch-path-not-in-xrd` without an XRD), because linting a
//! Composition alone says nothing about where its functions live. A step with an
//! empty `functionRef.name` is always an error.
//!
//! Since Crossplane 2.5 a step may instead set `function`, an OCI reference by
//! digest that Crossplane installs itself (alpha). Such a step has no name to
//! look up, but Crossplane rejects a reference without a digest. It also requires
//! exactly one of the two, so a step with neither, both, or an empty `function`
//! is always an error.

use super::{Doc, Rule};
use crate::diagnostic::{Diagnostic, Severity};
use crate::yamlpath::YamlPath;

pub struct CompositionMissingFunction;

pub const ID: &str = "composition-missing-function";

/// Is `s` shaped like `registry/repo[:tag]@algorithm:hex`? Looser than Crossplane's
/// own validation, which also restricts the characters in the registry and repository.
fn is_digest_reference(s: &str) -> bool {
    let Some((name, digest)) = s.split_once('@') else {
        return false;
    };
    let Some((algorithm, hex)) = digest.split_once(':') else {
        return false;
    };
    let lower_alnum = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.split_once('/')
        .is_some_and(|(registry, repo)| !registry.is_empty() && !repo.is_empty())
        && !algorithm.is_empty()
        && algorithm.chars().all(lower_alnum)
        && !hex.is_empty()
        && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

impl Rule for CompositionMissingFunction {
    fn id(&self) -> &'static str {
        ID
    }
    fn description(&self) -> &'static str {
        "Pipeline step references a function that no loaded Function declares"
    }
    fn severity(&self) -> Severity {
        Severity::Error
    }
    fn check(&self, doc: &Doc) -> Vec<Diagnostic> {
        let Some(comp) = doc.composition() else {
            return Vec::new();
        };
        let functions = doc.function_names();
        let mut out = Vec::new();
        for (i, step) in comp.spec.pipeline.iter().enumerate() {
            let step_path = YamlPath::new().key("spec").key("pipeline").idx(i);
            let (path, message) = match (&step.function_ref, &step.function) {
                (Some(_), Some(_)) => (
                    step_path,
                    format!(
                        "step '{}' sets both functionRef and function; exactly one is allowed",
                        step.step
                    ),
                ),
                (Some(function_ref), None) => {
                    let name = function_ref.name.as_str();
                    let message = if name.is_empty() {
                        format!("step '{}' has an empty functionRef.name", step.step)
                    } else if !functions.is_empty() && !functions.contains(&name) {
                        format!(
                            "step '{}' references function '{name}' which is not declared by any loaded Function",
                            step.step
                        )
                    } else {
                        continue;
                    };
                    (step_path.key("functionRef").key("name"), message)
                }
                (None, Some(function)) if function.is_empty() => (
                    step_path.key("function"),
                    format!("step '{}' has an empty function", step.step),
                ),
                (None, Some(function)) if !is_digest_reference(function) => (
                    step_path.key("function"),
                    format!(
                        "step '{}' sets function to '{function}', which is not a fully qualified OCI reference by digest (registry/repository@sha256:...)",
                        step.step
                    ),
                ),
                // Referenced by OCI digest: Crossplane installs it, there is no name to look up.
                (None, Some(_)) => continue,
                (None, None) => (
                    step_path,
                    format!("step '{}' sets neither functionRef nor function", step.step),
                ),
            };
            out.push(doc.diagnostic(ID, Severity::Error, &path, message));
        }
        out
    }
}
