from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest

from prepare_nextest_version import prepare
from prepare_nextest_version import run_with_snapshot_version


class NextestVersionTests(unittest.TestCase):
    def test_bazel_failure_restores_original_files_and_exit_code(self):
        with TemporaryDirectory() as directory:
            workspace = Path(directory)
            manifest = workspace / "Cargo.toml"
            lock = workspace / "Cargo.lock"
            original = b'[workspace.package]\r\nversion = "0.177.3"\r\n'
            local = b'[[package]]\nname = "codex-cli"\nversion = "0.177.3"\n'
            manifest.write_bytes(original)
            lock.write_bytes(local)
            command = [
                sys.executable,
                "-c",
                "import sys, pathlib; sys.exit(3 if all('0.0.0' in pathlib.Path(p).read_text() for p in sys.argv[1:]) else 1)",
                str(manifest),
                str(lock),
            ]
            self.assertEqual(run_with_snapshot_version(workspace, command), 3)
            self.assertEqual(
                (manifest.read_bytes(), lock.read_bytes()), (original, local)
            )

    def test_only_local_release_packages_change(self):
        with TemporaryDirectory() as directory:
            workspace = Path(directory)
            manifest = workspace / "Cargo.toml"
            lock = workspace / "Cargo.lock"
            header = '[workspace.package]\nversion = "0.177.3"\n'
            local = '[[package]]\nname = "codex-cli"\nversion = "0.177.3"\n'
            external = (
                '[[package]]\nname = "other"\nversion = "0.177.3"\n'
                'source = "registry+https://example.org/index"\n'
            )
            manifest.write_text(header, encoding="utf-8")
            lock.write_text(local + external, encoding="utf-8")
            prepare(workspace)
            prepare(workspace)
            self.assertEqual(manifest.read_text(), header.replace("0.177.3", "0.0.0"))
            self.assertEqual(
                lock.read_text(), local.replace("0.177.3", "0.0.0") + external
            )

    def test_other_baselines_are_untouched(self):
        with TemporaryDirectory() as directory:
            workspace = Path(directory)
            manifest = workspace / "Cargo.toml"
            contents = '[workspace.package]\nversion = "0.178.0"\n'
            manifest.write_text(contents, encoding="utf-8")
            prepare(workspace)
            self.assertEqual(manifest.read_text(), contents)
