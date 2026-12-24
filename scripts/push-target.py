#!/usr/bin/env python3
"""Print the folder each `git push` in a Claude Code Bash call would push from, one per line.

Reads the PreToolUse hook's JSON on stdin. Prints nothing when the command doesn't push (or only deletes
a branch, or is a dry run). Follows `cd folder &&`, `git -C folder` and plain NAME=value assignments. A push
hidden in an alias, a script or `bash -c "..."` isn't seen; CI still checks those.
"""

import json
import os
import re
import shlex
import sys

WRAPPERS = {"command", "builtin", "env", "exec", "nice", "nohup", "time", "timeout", "stdbuf", "then", "do", "else", "!", "{"}
TAKES_VALUE = {"-C", "-c", "--git-dir", "--work-tree", "--namespace", "--exec-path"}


def words(command: str) -> list[str]:
    lexer = shlex.shlex(command.replace("\\\n", " "), posix=True, punctuation_chars=";&|()\n")
    lexer.whitespace, lexer.whitespace_split, lexer.commenters = " \t\r", True, ""
    return list(lexer)


def targets(command: str, cwd: str) -> list[str]:
    try:
        tokens = words(command)
    except ValueError:  # quotes shlex can't follow
        return [cwd] if re.search(r"\bgit\b[^\n;&|]*\bpush\b", command) else []
    segments, names, found = [[]], dict(os.environ), []
    for token in tokens:
        if token and not token.strip(";&|()\n"):
            segments.append([])
        else:
            segments[-1].append(token)

    def value(word: str) -> str:
        filled = re.sub(r"\$\{?(\w+)\}?", lambda m: names.get(m[1], m[0]), word)
        return os.path.expanduser(filled)

    def folder(base: str, word: str) -> str:
        path = os.path.normpath(os.path.join(base, value(word)))
        return path if os.path.isdir(path) else base

    for segment in segments:
        at = 0
        while at < len(segment) and re.match(r"\w+=", segment[at]):
            at += 1
        if at == len(segment):
            for assignment in segment:
                name, _, content = assignment.partition("=")
                names[name] = value(content)
            continue
        while at < len(segment) and (
            segment[at] in WRAPPERS or re.match(r"\w+=|-|\d+[smh]?$", segment[at])
        ):
            at += 1
        rest = segment[at:]
        if rest[:1] == ["cd"] and len(rest) > 1:
            cwd = folder(cwd, rest[-1])
        if not rest or os.path.basename(rest[0]) != "git":
            continue
        where, i = cwd, 1
        while i < len(rest) and rest[i].startswith("-"):
            if rest[i] == "-C" and i + 1 < len(rest):
                where = folder(where, rest[i + 1])
            i += 2 if rest[i] in TAKES_VALUE else 1
        if rest[i : i + 1] == ["push"] and not {"--delete", "-d", "--dry-run", "-n", "--help"} & set(rest[i:]):
            if where not in found:
                found.append(where)
    return found


if __name__ == "__main__":
    call = json.load(sys.stdin)
    print("\n".join(targets(call.get("tool_input", {}).get("command", ""), call.get("cwd") or os.getcwd())))
