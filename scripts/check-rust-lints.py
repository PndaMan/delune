#!/usr/bin/env python3
"""Run clippy and fail on what this branch would break in CI.

    scripts/check-rust-lints.py BASE     (a commit; lines changed since it are this branch's)

CI uses the newest stable clippy with every warning an error. The clippy on this machine may be older and
warn about code CI is happy with, so its own lints count only on lines the branch changed. Errors and the
compiler's own warnings (an unused import, dead code) count everywhere. The rest is only counted.
"""

import json
import re
import subprocess
import sys

CLIPPY = ["cargo", "clippy", "-q", "--workspace", "--all-targets", "--locked", "--message-format", "json"]


def git(*args: str) -> str:
    return subprocess.run(["git", *args], capture_output=True, text=True, check=True).stdout


def changed_lines(base: str) -> dict[str, list[tuple[int, int]]]:
    lines, file = {}, ""
    for line in git("diff", "-U0", "--no-ext-diff", "--no-color", base, "--", "*.rs").splitlines():
        if line.startswith("+++ "):
            file = line.removeprefix("+++ b/")
        elif hunk := re.match(r"@@ -\S+ \+(\d+)(?:,(\d+))? @@", line):
            first, count = int(hunk[1]), int(hunk[2] or 1)
            lines.setdefault(file, []).append((first, first + count - 1))
    for file in git("ls-files", "--others", "--exclude-standard", "--", "*.rs").splitlines():
        lines[file] = [(1, sys.maxsize)]
    return lines


def main() -> int:
    ours = changed_lines(sys.argv[1])
    run = subprocess.run(CLIPPY, capture_output=True, text=True)
    broken, elsewhere = {}, set()
    for line in run.stdout.splitlines():
        entry = json.loads(line) if line.startswith("{") else {}
        message = entry.get("message") if entry.get("reason") == "compiler-message" else None
        span = next((s for s in message["spans"] if s["is_primary"]), None) if message else None
        if not span:
            continue
        code = (message["code"] or {}).get("code", "")
        file, first, last = span["file_name"], span["line_start"], span["line_end"]
        text = f"{file}:{first}:{span['column_start']}: {message['message']}{f' [{code}]' if code else ''}"
        on_our_lines = any(a <= last and first <= b for a, b in ours.get(file, []))
        lint = code.startswith("clippy::") or code in ("unknown_lints", "renamed_and_removed_lints")
        if message["level"] != "error" and lint and not on_our_lines:
            elsewhere.add(text)
        else:
            broken[text] = None
    print("\n".join(broken))
    if run.returncode and not broken:
        print(run.stderr.strip() or "cargo clippy failed without saying why")
        return 1
    if elsewhere:
        print(f"(Not counted: {len(elsewhere)} clippy warnings on lines this branch didn't change.)")
    return 1 if broken else 0


if __name__ == "__main__":
    sys.exit(main())
