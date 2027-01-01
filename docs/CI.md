# CI design

Written before implementation; `.github/workflows/ci.yml` must match it.

## Triggers
- `pull_request` on every PR (no branch/path filters).
- `push` to `main`.
- `schedule`: weekly, Mondays 06:17 UTC, on `main`. Advisories are published against the committed `Cargo.lock` at any time, so without this they first show up as a failed `audit` on the next unrelated PR. All three jobs run; only `audit` (and `test`, which depends on it) can change between runs of the same commit. GitHub disables scheduled workflows in a public repository after 60 days without repository activity; re-enable it from the Actions tab.

A new push to a pull request cancels its previous run (`concurrency`, grouped by pull request number). Runs on `main` and on the schedule are never cancelled.

## Principles
- Keyless: no secrets, no tokens beyond the default read-only `GITHUB_TOKEN` (`permissions: contents: read`).
- Pinned toolchain: Rust `1.101.0`, same version as `rust-toolchain.toml`. Update both together.
- `Cargo.lock` is committed; jobs use `--locked`.
- Actions pinned to a full commit SHA, with the version in a comment: `actions/checkout`, `Swatinem/rust-cache`, `dtolnay/rust-toolchain` (with the explicit toolchain input). A tag or branch can be moved to different code; a SHA cannot. Dependabot opens one pull request a month to update them (`.github/dependabot.yml`).
- `cargo-audit` is a prebuilt release, pinned by version and SHA-256 in the workflow. Dependabot does not update it; change both together by hand.

## Jobs
| Job | Blocking | Time limit | Steps |
|---|---|---|---|
| `lint` | yes | 10 min | `cargo fmt --check`; `cargo clippy --all-targets --locked -- -D warnings` |
| `audit` | yes, through `test` | 5 min | install the prebuilt `cargo-audit`; `cargo-audit audit` |
| `test` | yes | 10 min | fail unless `lint` and `audit` passed; `cargo test --locked` |

`lint` and `audit` run in parallel; `test` starts when both are done and runs the tests only if both passed. It uses `if: always()` with an explicit check of their results, because a job skipped through `needs` satisfies a required status check: with `needs` alone, a failed `audit` would let an untested pull request merge.

A new advisory therefore blocks every pull request until the dependency is updated. If there is no fix yet, ignore that advisory in `.cargo/audit.toml` with a comment saying why. On the scheduled run it fails the workflow, so GitHub notifies.

Job names are exactly `lint`, `test`, `audit` so they can be used as required status checks (`lint` and `test` only).

## Later
- SARIF upload of xplint's own results (`github/codeql-action/upload-sarif`). Stage 4 landed `--format sarif` and an example workflow for repositories that use xplint ([sarif-upload.md](sarif-upload.md)), but this repository's CI does not upload yet. When it does, it needs `security-events: write` on that job only.
