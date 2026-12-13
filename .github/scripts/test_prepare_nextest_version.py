from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from prepare_nextest_version import prepare


class NextestVersionTests(unittest.TestCase):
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
            self.assertEqual(lock.read_text(), local.replace("0.177.3", "0.0.0") + external)

    def test_other_baselines_are_untouched(self):
        with TemporaryDirectory() as directory:
            workspace = Path(directory)
            manifest = workspace / "Cargo.toml"
            contents = '[workspace.package]\nversion = "0.178.0"\n'
            manifest.write_text(contents, encoding="utf-8")
            prepare(workspace)
            self.assertEqual(manifest.read_text(), contents)
