# Examples

Small XRD + Composition + Function sets for trying xplint's core rules. The
`clean/` set must produce no findings; each `violations/` set triggers exactly
one rule. `violations/required-without-default` shows a rule that is off by default,
so it comes with a `.xplint.yaml` that turns it on. `tests/examples.rs` lints this
whole directory and asserts the table below, so it cannot drift.

All files are linted together as one corpus (Functions and XRDs are looked up
across every loaded file), so names are unique per set.

| File | Rule | Severity | Line | Finding |
|---|---|---|---|---|
| `clean/database.yaml` | none | n/a | n/a | XRD with defaults on required fields, Function declared, one base with `deletionPolicy`, one with `managementPolicies`, valid patch paths |
| `violations/required-without-default/xrd.yaml` | `xrd-required-without-default` | warning (off by default) | 22 | `spec.region` is required but has no default |
| `violations/missing-function/composition.yaml` | `composition-missing-function` | error | 20 | step references `function-not-installed`; only `function-auto-ready` is declared |
| `violations/missing-deletion-policy/composition.yaml` | `composition-missing-deletion-policy` | warning | 22 | base sets neither `deletionPolicy` nor `managementPolicies` |
| `violations/patch-path-not-in-xrd/database.yaml` | `patch-path-not-in-xrd` | error | 56 | `fromFieldPath: spec.sizee` is not in the XRD schema |
| `violations/patch-path-not-in-xrd/database.yaml` | `patch-path-not-in-xrd` | error | 60 | `toFieldPath: status.endpoint` (on the composite) is not in the XRD schema |

## Passing examples by provider

`clean/aws/`, `clean/gcp/` and `clean/azure/` hold the same seven scenarios, each
using that provider's own resources:

| File | Shows | AWS | GCP | Azure |
|---|---|---|---|---|
| `namespaced-v2.yaml` | v2 XRD with `scope: Namespaced`, a namespaced (`.m.`) managed resource with `managementPolicies`, patches on `status` and `spec.crossplane` | S3 Bucket | Storage Bucket | Storage Account |
| `patch-types.yaml` | `patchSets`, `CombineFromComposite`, `CombineToComposite`, array index, map key and free-form object paths | EC2 Subnet | Compute Subnetwork | VirtualNetwork |
| `multi-version.yaml` | two XRD versions; the patched field exists only in the one the Composition uses | ElastiCache Cluster | Redis Instance | RedisCache |
| `multi-step.yaml` | two pipeline steps, the second without `input` | S3 Bucket | Storage Bucket | ResourceGroup |
| `split-files/` | XRD, Composition and Function in separate files | SQS Queue | Pub/Sub Topic | Service Bus Queue |
| `serverless.yaml` | two linked resources, outputs copied to the composite's `status` | Lambda Function, IAM Role | Cloud Run Service, Service Account | Linux Function App, Service Plan |
| `database.yaml` | PostgreSQL with `deletionPolicy: Orphan`, so the data outlives the composite | RDS Instance, Subnet Group | Cloud SQL Instance, Database | Flexible Server, Database |

`clean/aws/platform.yaml` is the large one: an application platform with a network
across three zones, EKS, PostgreSQL, a cache, buckets, a job queue and alarms (81
resources in seven pipeline steps). It also shows environment patches, values passed
between resources through the composite's `status`, and a `deletionPolicy` set by a
patch. `tests/performance.rs` lints scaled-up copies of it and fails if the time grows
much faster than the input; to see the timings:

```
cargo test --release --test performance -- --nocapture
```

`clean/inline-ignore/xrd.yaml` uses no provider: it has a required field with no
sensible default, suppressed by an inline `# xplint-ignore` comment. The comment only
matters when `xrd-required-without-default` is turned on.

## Try it

Run these from the repo root (`cargo build` first, or use `cargo run --`):

```
xplint examples/clean        # exit 0, no output
xplint examples/clean/gcp    # one provider only
xplint examples              # exit 1: 3 errors, 1 warning (the table above, without the rule that is off)
xplint --config examples/violations/required-without-default/.xplint.yaml examples   # all of the table
xplint examples --format json
```

To see the other CLI features, copy a set and add a `.xplint.yaml`
(`rules: {composition-missing-function: off}`) or an inline
`# xplint-ignore: composition-missing-function` comment; see the main README.

Notes:
- `managementPolicies` counts as satisfying `composition-missing-deletion-policy`,
  and so does a patch that writes either field (see the rule's docs in the source).
- xplint does not look inside function-go-templating templates, so the resource
  in `multi-step.yaml` is not checked.
- `patch-path-not-in-xrd` checks only the composite side of a patch; paths on
  the composed resource are not validated.
