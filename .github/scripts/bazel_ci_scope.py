"""Select Bazel jobs for the checked-out PR merge or a full verification run."""

import json
import os
import subprocess
from pathlib import Path, PurePosixPath


LINUX = {"os": "ubuntu-24.04", "target": "x86_64-unknown-linux-gnu"}
MUSL = {"os": "ubuntu-24.04", "target": "x86_64-unknown-linux-musl"}
MAC = {"os": "macos-15", "target": "aarch64-apple-darwin"}
INTEL = {"os": "macos-15-intel", "target": "x86_64-apple-darwin"}
WINDOWS = {"os": "windows-latest", "target": "x86_64-pc-windows-gnullvm"}


def select_jobs(paths: list[str] | None, *, draft: bool) -> dict:
    full = paths is None
    linux = mac = windows = musl = False
    for path in paths or []:
        file = PurePosixPath(path)
        if path.startswith("docs/") or (
            file.suffix == ".md" and not path.startswith("codex-rs/")
        ):
            continue
        if path.startswith(("scripts/install/", "sdk/", "codex-cli/")):
            continue
        if (
            file.name in {"Cargo.toml", "Cargo.lock", "BUILD", "rust-toolchain.toml"}
            or file.suffix in {".bazel", ".bzl"}
            or not path.startswith("codex-rs/")
        ):
            full = not draft
        linux = True
        if draft and path.startswith(".github/workflows/"):
            continue
        windows |= "windows" in path or file.suffix == ".ps1"
        mac |= any(token in path for token in ("macos", "darwin", "seatbelt"))
        musl |= "musl" in path or "linux-sandbox" in path

    tests = []
    if full or mac:
        for shard in (1, 2):
            tests.extend({**platform, "shard": shard} for platform in (MAC, INTEL))
    lint = [MAC] if full or mac else []
    if full or linux:
        tests.append(LINUX)
        lint.append(LINUX)
    if full or musl:
        tests.append(MUSL)
    if full or windows:
        lint.append(WINDOWS)
    return {"tests": tests, "lint": lint, "windows": full or windows, "release": full}


def draft_targets(paths: list[str], root: Path) -> list[str]:
    targets = {"//codex-rs/ansi-escape:all", "//codex-rs/utils/absolute-path:all"}
    for path in paths:
        if not path.startswith("codex-rs/") or path in {
            "codex-rs/Cargo.lock",
            "codex-rs/Cargo.toml",
            "codex-rs/rust-toolchain.toml",
        }:
            continue
        for package in PurePosixPath(path).parents:
            if package == PurePosixPath("codex-rs"):
                return []
            if (root / package / "BUILD.bazel").is_file() and (
                root / package / "Cargo.toml"
            ).is_file():
                targets.add(f"//{package}/...")
                break
    return sorted(targets)


def plan_jobs(paths: list[str] | None, *, draft: bool, root: Path) -> dict:
    jobs = select_jobs(paths, draft=draft)
    targets = []
    if draft and paths and jobs["tests"] == [LINUX] and not jobs["windows"]:
        targets = draft_targets(paths, root)
        if targets:
            jobs["lint"] = []
    return {**jobs, "targets": targets}


def main() -> None:
    paths = None
    if os.environ["GITHUB_EVENT_NAME"] == "pull_request":
        base = os.environ["BASE_SHA"]
        if not base:
            raise ValueError("Missing PR base SHA")
        changed = subprocess.check_output(
            ["git", "diff", "--name-only", "--no-renames", "-z", base, "HEAD", "--"]
        )
        paths = [os.fsdecode(path) for path in changed.split(b"\0") if path]
    draft = os.environ.get("DRAFT") == "true"
    jobs = plan_jobs(paths, draft=draft, root=Path.cwd())
    for key, value in jobs.items():
        print(f"{key}={json.dumps(value)}")


if __name__ == "__main__":
    main()
