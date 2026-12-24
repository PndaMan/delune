#!/usr/bin/env python3
"""Find Swift Testing checks that Linux can't compile-check but the iPhone build refuses.

    #expect(list.allSatisfy(\\.isReady))        // fails: "call can throw, but it is not marked with 'try'"
    #expect(list.allSatisfy { $0.isReady })     // fine

When the whole condition is one call, the macro takes the call apart and passes its arguments on
by hand. A key path given to a function that rethrows then counts as a closure that may throw.
A trailing closure, a comparison (`list.map(\\.id) == [1]`), `&&`, `try` and `await` are left whole,
so they compile and are not reported.

    scripts/check-swift-tests.py [file or folder ...]     (default: ios/)
"""

import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True
from swift_text import blank, line_of, matching, split_top  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
MACRO = re.compile(r"#(expect|require)\s*\(")
# The standard library's rethrowing functions a key path fits.
RETHROWS = {
    "allSatisfy", "compactMap", "contains", "count", "drop", "filter", "first", "firstIndex", "flatMap",
    "last", "lastIndex", "map", "partition", "prefix", "split",
}


def trimmed(text: str, start: int, end: int) -> tuple[int, int]:
    while start < end and text[start].isspace():
        start += 1
    while end > start and text[end - 1].isspace():
        end -= 1
    return start, end


def unwrapped(text: str, start: int, end: int) -> tuple[int, int]:
    """The condition without `!` in front and brackets around it, as the macro sees it."""
    while True:
        start, end = trimmed(text, start, end)
        if text[start:end].startswith("!"):
            start += 1
        elif text[start:end].startswith("(") and matching(text, start) == end - 1:
            start, end = start + 1, end - 1
        else:
            return start, end


def shape(text: str) -> str:
    """`text` with every bracketed group emptied and the spaces that don't matter gone."""
    out, i = [], 0
    while i < len(text):
        if text[i] in "([{":
            close = matching(text, i)
            if close < 0:
                return "?"
            out.append(text[i] + text[close])
            i = close
        else:
            out.append(text[i])
        i += 1
    return re.sub(r"\s*\{\}", "{}", re.sub(r"\s*\.\s*", ".", "".join(out)))


def problems(source: str) -> list[tuple[int, str, str]]:
    """(line, function, key path argument) for each check the iPhone build would refuse."""
    text, found = blank(source), []
    for macro in MACRO.finditer(text):
        opening = macro.end() - 1
        closing = matching(text, opening)
        if closing < 0:
            continue
        first = split_top(text[opening + 1 : closing])[0]
        start, end = unwrapped(text, opening + 1 + first[0], opening + 1 + first[1])
        condition = text[start:end]
        if re.search(r"\b(try|await|unsafe)\b", condition):
            continue
        # One chain of names, calls and subscripts that ends in a call: no operator, no trailing closure.
        call = re.fullmatch(r"[\w`$.?!()\[\]{}<>]*?`?(\w+)`?\(\)", shape(condition))
        if not call or call[1] not in RETHROWS:
            continue
        at = max(i for i in range(start, end) if text[i] == "(" and matching(text, i) == end - 1)
        for a, b in split_top(text[at + 1 : end - 1]):
            argument = source[at + 1 + a : at + 1 + b].strip()
            if re.match(r"(\w+\s*:\s*)?\\", argument):
                found.append((line_of(source, macro.start()), call[1], argument))
    return found


def main() -> int:
    paths = [Path(a) for a in sys.argv[1:]] or [ROOT / "ios"]
    files = [f for p in paths for f in (sorted(p.rglob("*.swift")) if p.is_dir() else [p])]
    bad = 0
    for file in files:
        for line, function, argument in problems(file.read_text(encoding="utf-8")):
            path = argument.split(":", 1)[-1].strip() if not argument.startswith("\\") else argument
            member = re.sub(r"^\\\w*", "", path)
            shown = file.resolve()
            shown = shown.relative_to(ROOT) if shown.is_relative_to(ROOT) else file
            print(f"{shown}:{line}: {function}({argument}) as the whole #expect or #require doesn't compile on the "
                  f"iPhone build. Write {function} {{ $0{member} }} instead.")
            bad += 1
    if bad:
        return 1
    print(f"Swift tests: {len(files)} files, nothing the iPhone build would refuse.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
