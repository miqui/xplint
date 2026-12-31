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
//! look up and is not checked. Crossplane requires exactly one of the two, so a
//! step with neither, or with an empty `function`, is always an error.

use super::{Doc, Rule};
use crate::diagnostic::{Diagnostic, Severity};
use crate::yamlpath::YamlPath;

pub struct CompositionMissingFunction;

pub const ID: &str = "composition-missing-function";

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
                (Some(function_ref), _) => {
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
