//! `patch-path-not-in-xrd`: patch field paths on the composite that the XRD schema lacks.
//!
//! For each Composition, the XRD is found via `compositeTypeRef` among the loaded
//! documents. The rule is skipped when no XRD for that group and kind is loaded;
//! when one is but it lacks the referenced version, that is the finding. Only the
//! composite (XR) side of a patch is checked, since the composed resource schema is
//! not known: `fromFieldPath` for `FromCompositeFieldPath` (the default) and
//! `CombineFromComposite`, `toFieldPath` for `ToCompositeFieldPath` (which defaults
//! to `fromFieldPath`) and `CombineToComposite`. Patches are read from
//! `input.resources[*].patches`, `input.patchSets[*].patches` and
//! `input.environment.patches` of function-patch-and-transform steps.
//!
//! Schema walking: `properties` entries must exist; `additionalProperties`
//! schemas and `x-kubernetes-preserve-unknown-fields` allow anything below;
//! an object schema without `properties` is treated as free-form. `apiVersion`,
//! `kind` and `metadata.*` are always allowed. So are the fields Crossplane adds
//! to the composite's `spec` and `status`, which differ between legacy (v1) and v2
//! composites (see crossplane-runtime `pkg/xcrd/schemas.go`). Malformed paths are
//! reported; paths using `[*]` are skipped.

use super::{Doc, Rule};
use crate::diagnostic::{Diagnostic, Severity};
use crate::model::Xrd;
use crate::yamlpath::{check_field_path, parse_field_path, Seg, YamlPath};
use serde_yaml_ng::Value;

pub struct PatchPathNotInXrd;

pub const ID: &str = "patch-path-not-in-xrd";

/// Fields Crossplane adds to a composite resource, outside the XRD's own schema.
struct Reserved {
    spec: &'static [&'static str],
    status: &'static [&'static str],
}

/// Legacy composites. `environmentConfigRefs` and `publishConnectionDetailsTo` are
/// gone in Crossplane 2 but were added by v1 releases.
const LEGACY: Reserved = Reserved {
    spec: &[
        "compositionRef",
        "compositionSelector",
        "compositionRevisionRef",
        "compositionRevisionSelector",
        "compositionUpdatePolicy",
        "claimRef",
        "environmentConfigRefs",
        "resourceRefs",
        "writeConnectionSecretToRef",
        "publishConnectionDetailsTo",
    ],
    status: &["conditions", "connectionDetails", "claimConditionTypes"],
};

/// v2 composites (`scope: Namespaced` or `Cluster`). `status.crossplane` is reserved
/// since Crossplane 2.5 (it holds `status.crossplane.deletionPolicy`).
const MODERN: Reserved = Reserved {
    spec: &["crossplane"],
    status: &["conditions", "crossplane"],
};

impl Reserved {
    fn contains(&self, segs: &[Seg]) -> bool {
        let [Seg::Key(root), Seg::Key(field), ..] = segs else {
            return false;
        };
        let fields = match root.as_str() {
            "spec" => self.spec,
            "status" => self.status,
            _ => return false,
        };
        fields.contains(&field.as_str())
    }
}

impl Rule for PatchPathNotInXrd {
    fn id(&self) -> &'static str {
        ID
    }
    fn description(&self) -> &'static str {
        "Patch fromFieldPath/toFieldPath is not defined in the XRD schema"
    }
    fn severity(&self) -> Severity {
        Severity::Error
    }
    fn check(&self, doc: &Doc) -> Vec<Diagnostic> {
        let Some(comp) = doc.composition() else {
            return Vec::new();
        };
        let type_ref = &comp.spec.composite_type_ref;
        let (_, version) = crate::model::split_api_version(&type_ref.api_version);
        let Some(xrd) = doc.find_xrd(&type_ref.api_version, &type_ref.kind) else {
            if !doc.has_xrd_for_kind(&type_ref.api_version, &type_ref.kind) {
                return Vec::new();
            }
            let path = YamlPath::new()
                .key("spec")
                .key("compositeTypeRef")
                .key("apiVersion");
            let message = format!(
                "version '{version}' is not defined in the loaded XRD for {}",
                type_ref.kind
            );
            return vec![doc.diagnostic(ID, Severity::Error, &path, message)];
        };
        let Some(schema) = version_schema(xrd, version) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, step) in comp.spec.pipeline.iter().enumerate() {
            let Some(input) = step.input.as_ref() else {
                continue;
            };
            let base = YamlPath::new()
                .key("spec")
                .key("pipeline")
                .idx(i)
                .key("input");
            let ctx = Ctx {
                doc,
                schema,
                legacy: xrd.is_legacy(),
            };
            if let Some(Value::Sequence(res)) = input.get("resources") {
                for (j, r) in res.iter().enumerate() {
                    let p = base.key("resources").idx(j).key("patches");
                    ctx.patches(r.get("patches"), &p, &mut out);
                }
            }
            if let Some(Value::Sequence(sets)) = input.get("patchSets") {
                for (j, s) in sets.iter().enumerate() {
                    let p = base.key("patchSets").idx(j).key("patches");
                    ctx.patches(s.get("patches"), &p, &mut out);
                }
            }
            if let Some(environment) = input.get("environment") {
                let p = base.key("environment").key("patches");
                ctx.patches(environment.get("patches"), &p, &mut out);
            }
        }
        out
    }
}

fn version_schema<'a>(xrd: &'a Xrd, version: &str) -> Option<&'a Value> {
    xrd.spec
        .versions
        .iter()
        .find(|v| v.name == version)?
        .schema
        .as_ref()?
        .open_api_v3_schema
        .as_ref()
}

struct Ctx<'a, 'd> {
    doc: &'a Doc<'d>,
    schema: &'a Value,
    /// Is the composite a legacy (v1) one?
    legacy: bool,
}

impl Ctx<'_, '_> {
    fn patches(&self, patches: Option<&Value>, path: &YamlPath, out: &mut Vec<Diagnostic>) {
        let Some(Value::Sequence(list)) = patches else {
            return;
        };
        for (k, patch) in list.iter().enumerate() {
            let p = path.idx(k);
            let kind = patch
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("FromCompositeFieldPath");
            match kind {
                "FromCompositeFieldPath" => self.check(patch, "fromFieldPath", &p, out),
                "ToCompositeFieldPath" => {
                    let field = if patch.get("toFieldPath").is_some_and(|v| !v.is_null()) {
                        "toFieldPath"
                    } else {
                        "fromFieldPath" // what Crossplane patches to by default
                    };
                    self.check(patch, field, &p, out);
                }
                "CombineFromComposite" => {
                    if let Some(Value::Sequence(vars)) =
                        patch.get("combine").and_then(|c| c.get("variables"))
                    {
                        let vp = p.key("combine").key("variables");
                        for (m, var) in vars.iter().enumerate() {
                            self.check(var, "fromFieldPath", &vp.idx(m), out);
                        }
                    }
                }
                "CombineToComposite" => self.check(patch, "toFieldPath", &p, out),
                _ => {}
            }
        }
    }

    fn check(&self, node: &Value, field: &str, path: &YamlPath, out: &mut Vec<Diagnostic>) {
        let Some(raw) = node.get(field).and_then(Value::as_str) else {
            return;
        };
        let message = if let Err(why) = check_field_path(raw) {
            format!("path '{raw}' is not a valid field path: {why}")
        } else {
            let Some(segs) = parse_field_path(raw) else {
                return; // a wildcard
            };
            if xr_path_exists(self.schema, self.legacy, &segs) {
                return;
            }
            let (other, other_name) = if self.legacy {
                (MODERN, "v2")
            } else {
                (LEGACY, "legacy (v1)")
            };
            let hint = if other.contains(&segs) {
                format!("; only {other_name} composite resources have it")
            } else {
                String::new()
            };
            format!("path '{raw}' is not defined in the XRD schema{hint}")
        };
        out.push(
            self.doc
                .diagnostic(ID, Severity::Error, &path.key(field), message),
        );
    }
}

/// Does `segs` (rooted at the composite resource) exist per the XRD schema?
fn xr_path_exists(root: &Value, legacy: bool, segs: &[Seg]) -> bool {
    let reserved = if legacy { LEGACY } else { MODERN };
    match segs.first() {
        Some(Seg::Key(k)) => match k.as_str() {
            "apiVersion" | "kind" | "metadata" => true,
            "spec" | "status" => reserved.contains(segs) || schema_has(root, segs),
            _ => false,
        },
        _ => false,
    }
}

fn schema_has(schema: &Value, segs: &[Seg]) -> bool {
    if schema.get("x-kubernetes-preserve-unknown-fields") == Some(&Value::Bool(true)) {
        return true;
    }
    let ty = schema.get("type").and_then(Value::as_str);
    match segs.first() {
        None => true,
        Some(Seg::Key(k)) => {
            if matches!(
                ty,
                Some("string" | "integer" | "number" | "boolean" | "array")
            ) {
                return false;
            }
            if let Some(child) = schema.get("properties").and_then(|p| p.get(k.as_str())) {
                return schema_has(child, &segs[1..]);
            }
            match schema.get("additionalProperties") {
                Some(Value::Bool(true)) => true,
                Some(m @ Value::Mapping(_)) => schema_has(m, &segs[1..]),
                _ => schema.get("properties").is_none(),
            }
        }
        Some(Seg::Idx(_)) => match (ty, schema.get("items")) {
            (Some("array") | None, Some(items)) => schema_has(items, &segs[1..]),
            (Some("array") | None, None) => true,
            _ => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Value {
        serde_yaml_ng::from_str(
            "type: object
properties:
  spec:
    type: object
    properties:
      size: {type: string}
      tags: {type: object, additionalProperties: {type: string}}
      free: {type: object, x-kubernetes-preserve-unknown-fields: true}
      loose: {type: object}
      items:
        type: array
        items:
          type: object
          properties:
            name: {type: string}
",
        )
        .unwrap()
    }

    /// Does `p` exist on a v2 composite with the schema above?
    fn ok(p: &str) -> bool {
        xr_path_exists(&schema(), false, &parse_field_path(p).unwrap())
    }

    fn ok_legacy(p: &str) -> bool {
        xr_path_exists(&schema(), true, &parse_field_path(p).unwrap())
    }

    #[test]
    fn resolves_against_schema() {
        assert!(ok("spec.size"));
        assert!(!ok("spec.sizee"));
        assert!(!ok("spec.size.deeper"));
        assert!(ok("spec.tags.anything"));
        assert!(ok("spec.free.a.b"));
        assert!(ok("spec.loose.a"));
        assert!(ok("spec.items[0].name"));
        assert!(!ok("spec.items[0].nope"));
        assert!(!ok("spec.items.name"));
        assert!(!ok("spec.size[0]"));
    }

    #[test]
    fn always_allowed_and_unknown_roots() {
        assert!(ok("metadata.labels[\"a.b\"]"));
        assert!(ok("metadata.name"));
        assert!(ok("status.conditions") && ok_legacy("status.conditions"));
        assert!(!ok("status.endpoint"));
        assert!(!ok("data.x"));
    }

    #[test]
    fn crossplane_fields_depend_on_the_kind_of_composite() {
        for p in [
            "spec.compositionRef.name",
            "spec.claimRef.namespace",
            "spec.writeConnectionSecretToRef.name",
            "status.connectionDetails.lastPublishedTime",
        ] {
            assert!(ok_legacy(p) && !ok(p), "{p}");
        }
        for p in [
            "spec.crossplane.compositionRef.name",
            "status.crossplane.deletionPolicy",
        ] {
            assert!(ok(p) && !ok_legacy(p), "{p}");
        }
    }

    #[test]
    fn status_crossplane_is_reserved_for_crossplane() {
        // Crossplane 2.5 writes `status.crossplane.deletionPolicy`; XRDs never declare it.
        assert!(ok("status.crossplane.deletionPolicy"));
        assert!(ok("status.crossplane"));
        // Only the reserved subtree is exempt, not look-alike or sibling status fields.
        assert!(!ok("status.crossplanes.deletionPolicy"));
        assert!(!ok("status.atProvider.crossplane"));
    }
}
