"""Use upstream's snapshot version only in the disposable nextest build checkout."""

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


if __name__ == "__main__":
    prepare(Path.cwd())
