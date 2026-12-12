import unittest

from bazel_ci_scope import INTEL, LINUX, MAC, MUSL, WINDOWS, select_jobs


class BazelScopeTest(unittest.TestCase):
    def test_main_and_manual_verify_all_platforms(self):
        self.assertEqual(
            select_jobs(None, draft=False),
            {
                "tests": [LINUX, MUSL, MAC, INTEL],
                "lint": [LINUX, MAC, WINDOWS],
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
                "tests": [LINUX, MAC, INTEL],
                "lint": [LINUX, MAC, WINDOWS],
                "windows": True,
                "release": False,
            },
        )

    def test_ready_for_review_expands_build_changes(self):
        for path in (
            "MODULE.bazel.lock",
            "codex-rs/Cargo.lock",
            ".github/workflows/bazel.yml",
        ):
            with self.subTest(path=path):
                self.assertEqual(
                    select_jobs([path], draft=False), select_jobs(None, draft=False)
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
