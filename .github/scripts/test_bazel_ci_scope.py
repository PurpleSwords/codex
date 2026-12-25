import unittest
from pathlib import Path

from bazel_ci_scope import INTEL, LINUX, MAC, MUSL, WINDOWS, plan_jobs, select_jobs


class BazelScopeTest(unittest.TestCase):
    def test_workflow_names_do_not_select_platforms(self):
        workflow = ".github/workflows/rust-release-windows.yml"
        jobs = select_jobs([workflow], draft=True)
        self.assertEqual(jobs["tests"], [LINUX])
        self.assertFalse(jobs["windows"])
        self.assertEqual(select_jobs([workflow], draft=False), jobs)

    def test_shared_shard_scripts_do_not_force_windows_for_a_build_change(self):
        root = Path(__file__).resolve().parents[2]
        paths = [
            ".github/scripts/select_windows_bazel_targets.py",
            ".github/scripts/test_select_windows_bazel_targets.py",
            "codex-rs/Cargo.lock",
        ]
        self.assertEqual(
            plan_jobs(paths, draft=False, root=root),
            plan_jobs(["codex-rs/Cargo.lock"], draft=False, root=root),
        )
        for path in ("codex-rs/windows-sandbox-rs/src/lib.rs", "scripts/setup.ps1"):
            with self.subTest(path=path):
                jobs = plan_jobs([*paths, path], draft=False, root=root)
                self.assertTrue(jobs["windows"])
                self.assertIn(WINDOWS, jobs["lint"])

    def test_ready_crate_edit_keeps_its_tests_and_linux_lint(self):
        root = Path(__file__).resolve().parents[2]
        jobs = plan_jobs(["codex-rs/core/src/client.rs"], draft=False, root=root)
        self.assertEqual(
            jobs,
            {
                "tests": [LINUX],
                "lint": [LINUX],
                "windows": False,
                "release": False,
                "targets": [
                    "//codex-rs/ansi-escape:all",
                    "//codex-rs/core/...",
                    "//codex-rs/utils/absolute-path:all",
                ],
            },
        )

    def test_draft_includes_changed_crates_once_and_falls_back_for_unknowns(self):
        root = Path(__file__).resolve().parents[2]
        paths = [
            "codex-rs/core/src/client.rs",
            "codex-rs/core/tests/suite/scenarios.rs",
            "codex-rs/utils/cli/src/legacy_fields.rs",
            "codex-rs/Cargo.lock",
        ]
        draft = plan_jobs(paths, draft=True, root=root)
        self.assertEqual(draft["lint"], [])
        self.assertEqual(
            draft["targets"],
            [
                "//codex-rs/ansi-escape:all",
                "//codex-rs/core/...",
                "//codex-rs/utils/absolute-path:all",
                "//codex-rs/utils/cli/...",
            ],
        )
        for changed, is_draft in (
            (paths + ["codex-rs/unknown.rs"], True),
            (paths + ["codex-rs/core/src/windows.rs"], True),
            (paths, False),
            (None, False),
        ):
            with self.subTest(paths=changed, draft=is_draft):
                jobs = plan_jobs(changed, draft=is_draft, root=root)
                self.assertEqual(jobs["targets"], [])
                self.assertIn(LINUX, jobs["lint"])

    def test_v8_consumer_changes_cover_both_macos_architectures(self):
        root = Path(__file__).resolve().parents[2]
        self.assertEqual(
            plan_jobs(["third_party/v8/BUILD.bazel"], draft=False, root=root),
            {
                "tests": [
                    {**MAC, "shard": 1},
                    {**INTEL, "shard": 1},
                    {**MAC, "shard": 2},
                    {**INTEL, "shard": 2},
                    LINUX,
                ],
                "lint": [MAC, LINUX],
                "windows": False,
                "release": False,
                "targets": [],
            },
        )

    def test_main_and_manual_verify_all_platforms(self):
        self.assertEqual(
            select_jobs(None, draft=False),
            {
                "tests": [
                    {**MAC, "shard": 1},
                    {**INTEL, "shard": 1},
                    {**MAC, "shard": 2},
                    {**INTEL, "shard": 2},
                    LINUX,
                    MUSL,
                ],
                "lint": [MAC, LINUX, WINDOWS],
                "windows": True,
                "release": True,
            },
        )

    def test_docs_only(self):
        self.assertEqual(
            select_jobs(["README.md", "docs/example.txt"], draft=False),
            {"tests": [], "lint": [], "windows": False, "release": False},
        )

    def test_shared_rust_and_musl(self):
        rust = "codex-rs/core/src/lib.rs"
        self.assertEqual(
            select_jobs([rust], draft=False),
            {"tests": [LINUX], "lint": [LINUX], "windows": False, "release": False},
        )
        self.assertEqual(
            select_jobs([rust, "codex-rs/linux-sandbox/src/lib.rs"], draft=True),
            {
                "tests": [LINUX, MUSL],
                "lint": [LINUX],
                "windows": False,
                "release": False,
            },
        )

    def test_platform_changes_accumulate(self):
        paths = ["codex-rs/windows-sandbox-rs/src/lib.rs", "codex-rs/core/src/macos.rs"]
        self.assertEqual(
            select_jobs(paths, draft=False),
            {
                "tests": [
                    {**MAC, "shard": 1},
                    {**INTEL, "shard": 1},
                    {**MAC, "shard": 2},
                    {**INTEL, "shard": 2},
                    LINUX,
                ],
                "lint": [MAC, LINUX, WINDOWS],
                "windows": True,
                "release": False,
            },
        )

    def test_ready_shared_build_changes_expand_linux_only(self):
        root = Path(__file__).resolve().parents[2]
        for path in (
            "MODULE.bazel.lock",
            "codex-rs/Cargo.lock",
            "workspace_root_test_launcher.sh.tpl",
            "workspace_root_test_launcher.bat.tpl",
            "defs.bzl",
            "codex-rs/core/BUILD.bazel",
        ):
            with self.subTest(path=path):
                self.assertEqual(
                    plan_jobs([path], draft=False, root=root),
                    {
                        "tests": [LINUX],
                        "lint": [LINUX],
                        "windows": False,
                        "release": False,
                        "targets": [],
                    },
                )
                self.assertEqual(
                    select_jobs([path], draft=True),
                    {
                        "tests": [LINUX],
                        "lint": [LINUX],
                        "windows": False,
                        "release": False,
                    },
                )
