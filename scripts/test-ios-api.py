#!/usr/bin/env python3
"""Tests for scripts/check-ios-api.py: each one breaks a copy of today's real files."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TYPES = (ROOT / "web/src/lib/api.generated.ts").read_text(encoding="utf-8")


class IosApi(unittest.TestCase):
    def run_with(self, types: str) -> subprocess.CompletedProcess:
        with tempfile.TemporaryDirectory() as folder:
            copy = Path(folder) / "api.ts"
            copy.write_text(types, encoding="utf-8")
            command = [sys.executable, ROOT / "scripts/check-ios-api.py", "--types", copy]
            return subprocess.run(command, capture_output=True, text=True)

    def change(self, kind: str, old: str, new: str) -> str:
        head, start, rest = TYPES.partition(f"export type {kind} = {{\n")
        body, end, tail = rest.partition("\n}\n")
        self.assertIn(old, body, f"{kind} has changed; update this test")
        return head + start + body.replace(old, new, 1) + end + tail

    def test_todays_files_agree(self):
        result = self.run_with(TYPES)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_renamed_field_fails(self):
        result = self.run_with(self.change("Hunt", "  requested_by:", "  asked_by:"))
        self.assertEqual(result.returncode, 1)
        self.assertRegex(result.stdout, r"Models\.swift:\d+: Hunt\.requestedBy is needed by the app")

    def test_a_field_that_becomes_nullable_fails(self):
        result = self.run_with(self.change("Hunt", "  artist: string", "  artist: string | null"))
        self.assertEqual(result.returncode, 1)
        self.assertRegex(result.stdout, r"Hunt\.artist is needed by the app, but the server may send null")

    def test_a_custom_decoder_is_read(self):
        # MemberDefaults decodes by hand: it needs permissions, and makes do without a quota.
        renamed = self.run_with(self.change("MemberDefaults", "  permissions:", "  rights:"))
        self.assertIn("MemberDefaults.permissions is needed", renamed.stdout)
        self.assertEqual(self.run_with(self.change("MemberDefaults", "  quota:", "  limits:")).returncode, 0)

    def test_a_field_the_app_does_not_need_passes(self):
        # `year` is optional in the app; `folders` is @Lossy, so a missing list reads as empty.
        self.assertEqual(self.run_with(self.change("Hunt", "  year:", "  released:")).returncode, 0)
        self.assertEqual(self.run_with(self.change("HealthFinding", "  folders:", "  places:")).returncode, 0)

    def test_a_new_file_format_is_not_a_pass(self):
        self.assertEqual(self.run_with("export interface Hunt {}\n").returncode, 1)


if __name__ == "__main__":
    unittest.main()
