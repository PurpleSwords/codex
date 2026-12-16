"""Use upstream's snapshot version only in disposable CI test checkouts."""

import subprocess
import sys
from pathlib import Path


def prepare(workspace: Path) -> None:
    manifest = workspace / "Cargo.toml"
    lock = workspace / "Cargo.lock"
    release = 'version = "0.177.3"'
    development = 'version = "0.0.0"'
    original = manifest.read_text(encoding="utf-8")
    marker = "[workspace.package]\n" + release
    if marker not in original:
        return

    packages = lock.read_text(encoding="utf-8").split("[[package]]")
    for index, package in enumerate(packages):
        if "\nsource = " not in package:
            packages[index] = package.replace(f"\n{release}\n", f"\n{development}\n", 1)
    lock.write_text("[[package]]".join(packages), encoding="utf-8")
    manifest.write_text(
        original.replace(marker, "[workspace.package]\n" + development, 1),
        encoding="utf-8",
    )


def run_with_snapshot_version(workspace: Path, command: list[str]) -> int:
    originals = {
        path: path.read_bytes()
        for path in (workspace / "Cargo.toml", workspace / "Cargo.lock")
    }
    try:
        prepare(workspace)
        return subprocess.run(command, check=False).returncode
    finally:
        for path, contents in originals.items():
            path.write_bytes(contents)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        sys.exit(run_with_snapshot_version(Path("codex-rs"), sys.argv[1:]))
    prepare(Path.cwd())
