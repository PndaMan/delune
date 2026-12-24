#!/usr/bin/env python3
"""Block the #expect that passes review and then fails to compile on the Mac.

  check_expects.py [file or folder...]   Check the Swift tests (ios/DeluneTests by default); fail on a hit.
  check_expects.py --self-test           Check the rule itself, on lines tried against Swift 6.3.3.

#expect and #require take a call apart and pass its arguments along. A key path handed to a rethrowing
method then counts as a function that can throw: "call can throw, but it is not marked with 'try'".

  #expect(list.allSatisfy(\\.done))        breaks
  #expect(!list.contains(where: \\.done))  breaks, `!` and brackets change nothing
  #expect(list.allSatisfy { $0.done })    fine
  #expect(list.filter(\\.done).isEmpty)    fine, the outermost expression isn't that call
  #expect(list.map(\\.id) == [1, 2])       fine, and so is anything with an operator, `try` or `await`

Not covered: `flatMap` (Optional's is fine, Array's isn't) and rethrowing functions of our own.
"""
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TESTS = ROOT / "ios/DeluneTests"

# Rethrowing methods that take a closure, and that argument's label. `map` and `count(where:)` aren't here:
# they have typed throws, which compiles.
RETHROWING = {
    "allSatisfy": None, "filter": None, "compactMap": None, "mapValues": None, "compactMapValues": None,
    "contains": "where", "first": "where", "last": "where", "firstIndex": "where", "lastIndex": "where",
    "indices": "where", "drop": "while", "prefix": "while", "split": "whereSeparator",
}

TOKENS = re.compile(r'(?P<line>//[^\n]*)|(?P<block>/\*)|(?P<string>(?P<hash>#*)(?P<quote>"""|"))')
OPEN, CLOSE = "([{", ")]}"


def end_of_block_comment(text, i):
    depth = 0
    for m in re.compile(r"/\*|\*/").finditer(text, i):
        depth += 1 if m[0] == "/*" else -1
        if not depth:
            return m.end()
    return len(text)


def end_of_string(text, i, quote, hashes):
    """`i` is just after the opening quote. Strings inside an interpolation are skipped whole."""
    while i < len(text):
        if text.startswith(quote + hashes, i):
            return i + len(quote + hashes)
        if text[i] == "\n" and quote == '"':
            return i
        if text.startswith("\\" + hashes, i):
            i += 1 + len(hashes)
            if text[i:i + 1] == "(":
                depth = 0
                while i < len(text):
                    m = TOKENS.match(text, i)
                    if m and m["string"]:
                        i = end_of_string(text, m.end(), m["quote"], m["hash"])
                        continue
                    depth += (text[i] == "(") - (text[i] == ")")
                    i += 1
                    if not depth:
                        break
                continue
        i += 1
    return i


def mask(text):
    """The same text, same length, with comments blanked and strings turned into names, so brackets match."""
    out, i = [], 0
    for m in iter(lambda: TOKENS.search(text, i), None):
        if m["string"]:
            end, fill = end_of_string(text, m.end(), m["quote"], m["hash"]), "s"
        else:
            end, fill = m.end() if m["line"] else end_of_block_comment(text, m.start()), " "
        out += [text[i:m.start()], re.sub(r"[^\n]", fill, text[m.start():end])]
        i = end
    return "".join(out) + text[i:]


def closing(text, i):
    """Where the bracket at `i` closes, or -1."""
    depth = 0
    for j in range(i, len(text)):
        depth += (text[j] in OPEN) - (text[j] in CLOSE)
        if not depth:
            return j
    return -1


def arguments(text, start, end):
    """(start, end) of each comma-separated argument, without the whitespace around it."""
    spans, i = [], start
    while start < end:
        if i >= end or text[i] == ",":
            spans.append(trim(text, start, min(i, end)))
            start = i + 1
        elif text[i] in OPEN:
            i = closing(text, i)
        i += 1
    return [(a, b) for a, b in spans if a < b]


def trim(text, a, b):
    while a < b and text[a].isspace():
        a += 1
    while a < b and text[b - 1].isspace():
        b -= 1
    return a, b


def unwrap(text, a, b, negation=False):
    """Drop the brackets around a whole expression, and `!` in front of it."""
    while a < b and (text[a] == "(" and closing(text, a) == b - 1 or negation and text[a] == "!"):
        a, b = trim(text, a + 1, b - 1 if text[a] == "(" else b)
    return a, b


def last_call(text, a, b):
    """(method name, index of its bracket) when text[a:b] is nothing but a chain ending in `.name(...)`."""
    flat, i, last = "", a, -1
    while i < b:
        if text[i] in OPEN:
            last, i = i, closing(text, i)
            # `list.filter { ... }.first(...)` is one chain: the space before the brace means nothing.
            flat = (flat.rstrip() if text[last] == "{" else flat) + "()"
        else:
            flat += text[i]
        i += 1
    flat = re.sub(r"\s*\.\s*", ".", flat)
    m = re.fullmatch(r"(?:[\w$`.()!]|\?(?!\?))+\.(\w+) ?\(\)", flat)
    return (m[1], last) if m and text[b - 1] == ")" else (None, -1)


def find(text):
    """(offset of the #expect, argument as written, argument that compiles, method) for each that breaks."""
    code = mask(text)
    for m in re.finditer(r"#(?:expect|require)\s*\(", code):
        end = closing(code, m.end() - 1)
        args = arguments(code, m.end(), end) if end > 0 else []
        if not args:
            continue
        name, bracket = last_call(code, *unwrap(code, *args[0], negation=True))
        if name not in RETHROWING:
            continue
        for a, b in arguments(code, bracket + 1, closing(code, bracket)):
            label = re.match(r"(\w+)\s*:\s*", code[a:b])
            if (label and label[1]) != RETHROWING[name]:
                continue
            start, a = a, a + (label.end() if label else 0)
            path = re.fullmatch(r"\\\s*(?:[A-Z]\w*(?:\.[A-Z]\w*)*)?(\.[^A-Z].*)", text[slice(*unwrap(code, a, b))], re.S)
            if path and not re.search(r"\sas\s", path[1]):
                steps = re.sub(r"^\.(self\b|(?=\[))", "", path[1])
                yield m.start(), text[start:b], f"{label[0] if label else ''}{{ $0{steps} }}", name


def complain(file, line, message, level="error"):
    print(f"{file}:{line}: {message}")
    if os.environ.get("GITHUB_ACTIONS"):
        print(f"::{level} file={file},line={line}::{message}")


def check(paths):
    files = sorted(f for p in paths for f in ([p] if p.is_file() else p.rglob("*.swift")))
    if not files:
        sys.exit("No Swift files to check")
    hits = 0
    for file in files:
        text = file.read_text()
        name = file.resolve().relative_to(ROOT) if file.resolve().is_relative_to(ROOT) else file
        for at, argument, fix, method in find(text):
            hits += 1
            line = text.count("\n", 0, at) + 1
            complain(name, line, f"{method}({argument}) doesn't compile here: #expect can't take the key path. "
                                 f"Write {method}({fix})")
    if hits:
        sys.exit(1)
    print(f"{len(files)} test files, no key path that #expect can't take")


# Each line was compiled with swift:6.3-noble (6.3.3, the Mac runners' version).
BREAKS = r"""
#expect(xs.allSatisfy(\.on))
#expect(xs.allSatisfy(\X.on))
#expect(ys.allSatisfy(\.self))
#expect(xs.allSatisfy((\.on)))
#expect(!xs.contains(where: \.on))
#expect(!(xs.contains(where: \.on)))
#expect((xs.contains(where: \.on)), "message")
#expect(!X.make(1, b: 2).contains(where: \.isNumber))
#expect("a) \(xs.map(\.name))".allSatisfy(\.isLetter))
#expect(xs[0].kids.allSatisfy(\.isEmpty))
#expect(xs.map(\.kids).allSatisfy(\.[0].isEmpty))
#expect(xs.filter { $0.on }.allSatisfy(\.on))
#expect((opt ?? []).allSatisfy(\.on))
#expect(dict["a"]!.allSatisfy(\.isLetter))
#expect(/* c */ xs.allSatisfy(\.on))
#expect(xs⏎    .filter(\.on)⏎    .allSatisfy(\.on))
#expect(⏎    xs.allSatisfy(⏎        \.on⏎    ),⏎    "why"⏎)
#expect(xs.allSatisfy(\.on) // c)⏎)
if x.on { #expect(xs.allSatisfy(\.on)) }
_ = try #require(xs.first(where: \.on))
_ = try #require(opt?.lastIndex(where: \.on), "message")
_ = try #require(opt?.split(maxSplits: 1, omittingEmptySubsequences: true, whereSeparator: \.on))
_ = try #require(opt?.first(where: \.on)?.kids.first(where: \.isEmpty))
"""
COMPILES = r"""
#expect(xs.allSatisfy { $0.on })
#expect(xs.allSatisfy({ $0.on }))
#expect(!xs.contains(where: { $0.on }))
#expect(xs.allSatisfy(\.on) == true)
#expect(xs.allSatisfy(\.on)⏎    && xs.isEmpty)
#expect(!xs.contains(where: \.on) && xs.allSatisfy(\.on))
#expect(!(xs.allSatisfy(\.on) && true))
#expect(opt?.allSatisfy(\.on) ?? false)
#expect(x.on ? xs.allSatisfy(\.on) : true)
#expect(xs.allSatisfy(\.on) as Bool)
#expect(xs.allSatisfy(\.on as (X) -> Bool))
#expect(try xs.allSatisfy(\.on))
#expect(await acts.allSatisfy(\.on))
#expect(wrap(xs.allSatisfy(\.on)))
#expect([xs.allSatisfy(\.on)].contains(true))
#expect(xs.map(\.name) == ["a"])
#expect(xs.filter(\.on).isEmpty)
#expect(xs.filter(\.on).contains { $0.on })
#expect(xs.filter(\.on).contains(x))
#expect(xs.first(where: \.on)?.on == true)
#expect(x.takesKP(\.on))
#expect(x.on, "\(xs.allSatisfy(\.on))")
#expect(throws: Never.self) { xs.allSatisfy(\.on) }
_ = try #require(opt?.map(\.on))
_ = try #require(xs.filter(\.on).first(where: { $0.on }))
_ = try #require(xs.last(where: \.on)?.name)
"""


def self_test():
    failed = 0
    for lines, wanted in ((BREAKS, 1), (COMPILES, 0)):
        for line in lines.strip().splitlines():
            case = line.replace("⏎", "\n")
            hits = list(find(case))
            fixed = case.replace(hits[0][1], hits[0][2]) if hits else ""
            if len(hits) != wanted or list(find(fixed)):
                failed += 1
                print(f"wanted {wanted}, found {len(hits)}: {line}")
    quiet = '// #expect(xs.allSatisfy(\\.on))\nlet s = "#expect(xs.allSatisfy(\\.on))"\n/* /* */ #expect(xs.allSatisfy(\\.on)) */'
    if list(find(quiet)):
        failed += 1
        print("found one in a comment or a string")
    if failed:
        sys.exit(1)
    print(f"{len((BREAKS + COMPILES).split(chr(10))) - 2} cases pass")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        check([Path(a) for a in sys.argv[1:]] or [TESTS])
