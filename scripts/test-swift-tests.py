#!/usr/bin/env python3
"""Tests for scripts/check-swift-tests.py. The first three failed real iPhone builds in December 2026."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

REFUSED = [
    r"#expect(groups[0].releases.allSatisfy(\.upcoming))",
    r'#expect(outbox.messages(from: "moonlit").allSatisfy(\.outgoing))',
    r"#expect(!WidgetDay.label(at(-3), now: now, calendar: calendar).contains(where: \.isNumber))",
    "#expect(\n    list\n        .filter { $0.ready } // (not this\n        .allSatisfy(\n            \\.outgoing\n        ),\n    \"why\"\n)",
    r"let first = try #require(list?.first(where: \Hunt.isReady))",
    r"#expect((list.allSatisfy(\.done)))",
]
FINE = [
    r"#expect(list.allSatisfy { $0.outgoing })",
    r'#expect(list.map(\.id) == ["a"])',
    r"#expect(!weekday.isEmpty && weekday.allSatisfy(\.isLetter))",
    r"#expect(Set(all.map(\.message)).count == all.count)",
    r"#expect(all.map(\.message).isEmpty)",
    r"#expect(try await api.hunts().allSatisfy(\.done))",
    r"await #expect(throws: APIError.self) { try await api.get(path) }",
    r"#expect(draft.watches(\.name))",
    r'#expect(text == "#expect(list.allSatisfy(\\.x))")',
    "// #expect(list.allSatisfy(\\.x))",
    r"let ok = list.allSatisfy(\.done)",
]


class SwiftTests(unittest.TestCase):
    def check(self, line: str) -> subprocess.CompletedProcess:
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "SomeTests.swift"
            file.write_text(f"import Testing\n{line}\n", encoding="utf-8")
            command = [sys.executable, ROOT / "scripts/check-swift-tests.py", folder]
            return subprocess.run(command, capture_output=True, text=True)

    def test_refused(self):
        for line in REFUSED:
            with self.subTest(line):
                result = self.check(line)
                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn("SomeTests.swift:2: ", result.stdout)

    def test_fine(self):
        for line in FINE:
            with self.subTest(line):
                result = self.check(line)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
