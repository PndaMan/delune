#!/usr/bin/env python3
"""Tests for scripts/push-target.py: which commands count as a push, and from where."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "push-target.py"


class PushTarget(unittest.TestCase):
    def found(self, command: str, cwd: str) -> list[str]:
        call = json.dumps({"cwd": cwd, "tool_input": {"command": command}})
        run = subprocess.run([sys.executable, SCRIPT], input=call, capture_output=True, text=True, check=True)
        return run.stdout.split()

    def test_pushes(self):
        with tempfile.TemporaryDirectory() as tree:
            for command in [
                f"cd {tree} && git push -u origin x",
                f"git -C {tree} push origin HEAD",
                f"git -c a=b -C {tree} push",
                f"cd {tree}\ngit add -A\ngit commit -m \"it's\"\ngit push 2>&1 | tail -3",
                f"W={tree}; cd $W && timeout 60 git push",
                f'(cd "{tree}" && HTTPS_PROXY= git push --force-with-lease)',
            ]:
                with self.subTest(command):
                    self.assertEqual(self.found(command, "/"), [tree])
            for command in ["git push", "git commit -m 'x' # don't\ngit push", "if true; then git push; fi"]:
                with self.subTest(command):
                    self.assertEqual(self.found(command, tree), [tree])

    def test_not_pushes(self):
        for command in [
            'git commit -m "then git push"', "echo git push", "git stash push -m x", "git log --grep push",
            "git push origin --delete old", "git push --dry-run", "ls",
        ]:
            with self.subTest(command):
                self.assertEqual(self.found(command, "/"), [])


if __name__ == "__main__":
    unittest.main()
