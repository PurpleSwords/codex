# Workflow Strategy

The workflows in this directory are split so that pull requests get fast, review-friendly signal while `main` still gets the full cross-platform verification pass.

## Pull Requests

- Required checks run against GitHub's synthetic merge commit, not the pull
  request head alone. This includes changes already on `main` and catches
  conflicts before they reach the branch.
- `blocking-ci.yml` cancels superseded runs for the same PR, never main pushes.
- `CI required` is the baseline check. Review `Bazel result` independently:
  changed functionality must pass its tests. Record any pre-existing failure
  with the baseline run, affected targets and review decision before accepting
  an exception. A failed job remains failed; it is not converted to success.
- Linux-only PRs run two smoke targets and the changed Rust crates. Unmapped
  Rust paths fall back to all Linux tests. Ready-for-review adds Linux Clippy
  and expands shared build and lockfile changes to all Linux tests. Platform
  source changes still select their platforms; workflow filenames do not.
- Draft V8 canaries defer CI wiring and `MODULE.bazel.lock`-only changes until
  ready for review. V8 version changes and direct V8 inputs still trigger builds.
- `bazel.yml` selects tests and Clippy from the cumulative PR diff. Ordinary
  Rust edits run on Linux GNU; platform-specific paths add their targets.
  Documentation-only changes outside Rust skip Bazel builds. Use manual `full`
  or a main push for the complete matrix, including native Windows and release checks.
- Dispatch `bazel.yml` with `suite=compare-01773` for four isolated jobs:
  Linux GNU network approval tests and Windows prompt-prefix compilation and
  sandbox tests, each on the candidate and the `58a34cdec0` Rust source tree.
  Both use the candidate's CI harness and corrected lockfiles. This is not an
  unmodified tag build. A focused pass does not certify the full release or
  excuse earlier failures. Review both source results before accepting exceptions.
- `rust-ci.yml` keeps the Cargo-native PR checks intentionally small:
  - `cargo fmt --check`
  - `cargo shear`
  - `tools/argument-comment-lint` package tests when the lint or its workflow wiring changes
- `argument-comment-advisory.yml` runs the Bazel lint matrix separately on relevant non-draft PRs and manual runs. Runner capacity failures cannot block `CI required`. Pushes to `main` use `rust-ci-full.yml` instead.
- Both macOS architectures run two independent Bazel test shards each. Each shard uploads distinct logs, but only the first saves the shared repository cache. Hosted Linux and macOS jobs limit test parallelism and omit Rust debug info during tests and release verification. Native Windows tests and release verification have a 360-minute budget.

## Post-Merge On `main`

- `bazel.yml` also runs on pushes to `main`.
  This re-verifies the merged Bazel path and populates the public GCS cache.
- `rust-ci-full.yml` is the full Cargo-native verification workflow.
  It keeps the heavier checks off the PR path while still validating them after merge:
  - the full Cargo `clippy` matrix
  - the full Cargo `nextest` matrix via per-platform archive-backed shards
  - Windows ARM64 nextest archives cross-compiled on Windows x64, then replayed on native Windows ARM64 shards
  - release-profile Cargo builds
  - cross-platform `argument-comment-lint`
  - Linux remote-env tests

The `0.177.3` Bazel tests and nextest producer use the upstream `0.0.0`
development version for snapshot compatibility in disposable checkouts only.
The Bazel wrapper restores both manifests even on failure. Nextest builds with
`--locked` and packages the same CLI for all four remote shards. Release and
npm jobs do not run this preparation. Linux x64 nextest uses a derived copy of
the verified V8 152.2.0 binding to match the native 64-byte inline limit;
the downloaded artifacts and their checksum verification stay unchanged.

## Rule Of Thumb

- If a build/test/clippy check can be expressed in Bazel, prefer putting the PR-time version in `bazel.yml`.
- Keep `rust-ci.yml` fast enough that it usually does not dominate PR latency.
- Reserve `rust-ci-full.yml` for heavyweight Cargo-native coverage that Bazel does not replace yet.

### Public Bazel action cache

Set `CODEX_BAZEL_GCS_BUCKET` and `CODEX_BAZEL_GCS_WORKLOAD_IDENTITY_PROVIDER`
as GitHub Actions secrets in `openai/codex`. They identify the bucket and its
GitHub OIDC provider. The job exchanges its identity for temporary Google
credentials. Protected main pushes populate the cache. Protected main
dispatches and Rust release tags can read it. Pull requests build without
GCS credentials.

After a main push populates the cache and a separate runner reports a remote
cache hit, set the repository variable `CODEX_BAZEL_RELEASES` to `true` to
build the additional Bazel artifacts on Rust release tags. The release
workflow selects one build-system matrix for the build, signing, and
packaging jobs. Cargo artifacts remain the default.

Full Bazel, `rust-ci-full`, and V8 verification are not blanket prerequisites
for every fork PR. The tag workflow retains its own build, artifact verification
and publishing dependencies; do not waive those for a baseline test failure.
