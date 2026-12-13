# Workflow Strategy

The workflows in this directory are split so that pull requests get fast, review-friendly signal while `main` still gets the full cross-platform verification pass.

## Pull Requests

- Required checks run against GitHub's synthetic merge commit, not the pull
  request head alone. This includes changes already on `main` and catches
  conflicts before they reach the branch.
- `blocking-ci.yml` cancels superseded runs for the same PR, never main pushes.
- `bazel.yml` selects tests and Clippy from the cumulative PR diff. Ordinary
  Rust edits run on Linux GNU; platform-specific paths add their targets.
  Documentation-only changes outside Rust skip Bazel builds. Shared build
  and dependency changes expand to the full PR matrix on ready for review.
  Dispatch `bazel.yml` manually for full verification including native Windows.
- `rust-ci.yml` keeps the Cargo-native PR checks intentionally small:
  - `cargo fmt --check`
  - `cargo shear`
  - Advisory `argument-comment-lint` on macOS, Linux, and Windows for relevant non-draft PRs and manual runs (360 minutes per job). Drafts defer this matrix until ready for review; pushes to `main` rely on `rust-ci-full.yml` instead.
  - `tools/argument-comment-lint` package tests when the lint or its workflow wiring changes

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

The `0.177.3` nextest producer uses the upstream `0.0.0` development version
for snapshot compatibility in its disposable checkout only. It builds with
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

Once public Bazel CI passes, require the `Bazel result` check in the main
branch ruleset. It reports the result of the selected Bazel checks.
