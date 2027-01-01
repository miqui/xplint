//! `composition-missing-deletion-policy`: managed resources without an explicit deletion behavior.
//!
//! Checks each resource in function-patch-and-transform style input
//! (`input.resources[*]`). Only managed resources have these fields, so anything
//! else (plain Kubernetes objects, nested composites, provider configs) is skipped;
//! see [`is_managed`] for how they are told apart.
//!
//! The policy may be set in `base` or written by a patch, directly or through a
//! patch set. `managementPolicies` is the newer provider mechanism that supersedes
//! `deletionPolicy`, so either one satisfies the rule for cluster-scoped managed
//! resources. Namespaced ones (Crossplane v2, `.m.` API groups) have no
//! `deletionPolicy` field: there only `managementPolicies` counts, and setting
//! `deletionPolicy` is itself reported.

use super::{Doc, Pack, Rule};
use crate::diagnostic::{Diagnostic, Severity};
use crate::model::split_api_version;
use crate::yamlpath::{parse_field_path, Seg, YamlPath};
use serde_yaml_ng::Value;

pub struct CompositionMissingDeletionPolicy;

pub const ID: &str = "composition-missing-deletion-policy";

/// Kinds in provider API groups that configure the provider instead of managing something.
const PROVIDER_KINDS: &[&str] = &[
    "ProviderConfig",
    "ClusterProviderConfig",
    "ProviderConfigUsage",
    "StoreConfig",
];

/// A patch that writes to the composed resource: the field it writes and where it is declared.
struct Write<'a> {
    to: &'a str,
    at: YamlPath,
}

impl Write<'_> {
    /// Does it write `spec.<field>` or something below it?
    fn is_to_spec(&self, field: &str) -> bool {
        parse_field_path(self.to).is_some_and(|segs| {
            matches!(segs.as_slice(), [Seg::Key(a), Seg::Key(b), ..] if a == "spec" && b == field)
        })
    }
}

/// Patches applied to the composed resource `res`, with patch sets resolved.
/// `input` is the function input at `base`; `res` is its `resources[j]`.
fn writes<'a>(input: &'a Value, base: &YamlPath, res: &'a Value, j: usize) -> Vec<Write<'a>> {
    let mut out = Vec::new();
    let own = base.key("resources").idx(j).key("patches");
    for (k, patch) in items(res.get("patches")).enumerate() {
        if str_field(patch, "type") != Some("PatchSet") {
            out.extend(write_of(patch, own.idx(k)));
            continue;
        }
        let name = str_field(patch, "patchSetName");
        for (m, set) in items(input.get("patchSets")).enumerate() {
            if name.is_some() && str_field(set, "name") == name {
                let at = base.key("patchSets").idx(m).key("patches");
                out.extend(
                    items(set.get("patches"))
                        .enumerate()
                        .filter_map(|(n, p)| write_of(p, at.idx(n))),
                );
            }
        }
    }
    out
}

/// What `patch` writes on the composed resource, if it is that kind of patch.
fn write_of(patch: &Value, at: YamlPath) -> Option<Write<'_>> {
    let to = str_field(patch, "toFieldPath");
    let to = match str_field(patch, "type").unwrap_or("FromCompositeFieldPath") {
        "FromCompositeFieldPath" | "FromEnvironmentFieldPath" => {
            to.or_else(|| str_field(patch, "fromFieldPath"))
        }
        "CombineFromComposite" | "CombineFromEnvironment" => to,
        _ => None,
    }?;
    Some(Write { to, at })
}

fn items(list: Option<&Value>) -> impl Iterator<Item = &Value> {
    list.and_then(Value::as_sequence).into_iter().flatten()
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// Is this a managed resource? They are recognized by `spec.forProvider`, set in
/// the base or by a patch, or by a known cloud provider's API group.
fn is_managed(group: &str, kind: &str, spec: Option<&Value>, writes: &[Write]) -> bool {
    let known_provider = [Pack::Aws, Pack::Gcp, Pack::Azure]
        .iter()
        .any(|p| p.matches_group(group));
    spec.is_some_and(|s| s.get("forProvider").is_some())
        || writes.iter().any(|w| w.is_to_spec("forProvider"))
        || (known_provider && !PROVIDER_KINDS.contains(&kind))
}

/// Namespaced managed resources live in `.m.` API groups, e.g. `s3.aws.m.upbound.io`.
fn is_namespaced(group: &str) -> bool {
    group.split('.').any(|label| label == "m")
}

impl Rule for CompositionMissingDeletionPolicy {
    fn id(&self) -> &'static str {
        ID
    }
    fn description(&self) -> &'static str {
        "Composed resource sets neither deletionPolicy nor managementPolicies"
    }
    fn severity(&self) -> Severity {
        Severity::Warning
    }
    fn check(&self, doc: &Doc) -> Vec<Diagnostic> {
        let Some(comp) = doc.composition() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, step) in comp.spec.pipeline.iter().enumerate() {
            let Some(input) = step.input.as_ref() else {
                continue;
            };
            let input_path = YamlPath::new()
                .key("spec")
                .key("pipeline")
                .idx(i)
                .key("input");
            for (j, res) in items(input.get("resources")).enumerate() {
                let Some(base) = res.get("base") else {
                    continue;
                };
                let writes = writes(input, &input_path, res, j);
                let base_path = input_path.key("resources").idx(j).key("base");
                if let Some((path, message)) = check_resource(res, base, &base_path, &writes) {
                    out.push(doc.diagnostic(ID, Severity::Warning, &path, message));
                }
            }
        }
        out
    }
}

/// The problem with one composed resource, if any: where it is and what to say.
fn check_resource(
    res: &Value,
    base: &Value,
    base_path: &YamlPath,
    writes: &[Write],
) -> Option<(YamlPath, String)> {
    let spec = base.get("spec");
    let (group, _) = split_api_version(str_field(base, "apiVersion").unwrap_or(""));
    let kind = str_field(base, "kind").unwrap_or("");
    if !is_managed(group, kind, spec, writes) {
        return None;
    }
    let in_base = |field: &str| {
        spec.and_then(|s| s.get(field))
            .is_some_and(|v| !v.is_null())
    };
    let patch_to = |field: &str| writes.iter().find(|w| w.is_to_spec(field));
    let is_set = |field: &str| in_base(field) || patch_to(field).is_some();

    let name = str_field(res, "name").unwrap_or("?");
    let spec_path = if spec.is_some() {
        base_path.key("spec")
    } else {
        base_path.clone()
    };
    if is_namespaced(group) {
        let misplaced = if in_base("deletionPolicy") {
            Some(spec_path.key("deletionPolicy"))
        } else {
            patch_to("deletionPolicy").map(|w| w.at.clone())
        };
        if let Some(path) = misplaced {
            return Some((
                path,
                format!(
                    "namespaced managed resource '{name}' has no deletionPolicy field; use managementPolicies"
                ),
            ));
        }
        return (!is_set("managementPolicies")).then(|| {
            (
                spec_path,
                format!("namespaced managed resource '{name}' does not set managementPolicies"),
            )
        });
    }
    (!is_set("deletionPolicy") && !is_set("managementPolicies")).then(|| {
        (
            spec_path,
            format!(
                "composed resource '{name}' sets neither deletionPolicy nor managementPolicies"
            ),
        )
    })
}
