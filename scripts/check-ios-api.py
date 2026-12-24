#!/usr/bin/env python3
"""Check that the iPhone app can still read what the server sends.

The server's API types are generated into web/src/lib/api.generated.ts (scripts/generate-types.sh, which CI
keeps up to date). The app writes the same types by hand in ios/Delune/API. This compares the structs that
have the same name in both, and fails when the app needs a field that the server

  - doesn't have (renamed or removed), or
  - may send as null or leave out.

Either one makes the whole answer unreadable on the phone. Not compared, only listed with --verbose: Swift
types with no server type of the same name, enums, and the types of the fields.

    scripts/check-ios-api.py [--verbose] [--types FILE] [--swift FOLDER]
"""

import argparse
import re
import sys
from pathlib import Path

sys.dont_write_bytecode = True
from swift_text import blank, line_of, matching, split_top  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent


def camel(key: str) -> str:
    """What JSONDecoder's .convertFromSnakeCase makes of a key."""
    first, *rest = key.split("_")
    return first + "".join(part[:1].upper() + part[1:] for part in rest)


# The server's side: `export type Name = { field: type }`, as ts-rs writes and prettier formats it.


def server_types(source: str) -> dict[str, dict[str, bool]]:
    """Each object type's fields, and whether the server may leave one out or send null."""
    text = re.sub(r"/\*.*?\*/|//[^\n]*", lambda m: re.sub(r"[^\n]", " ", m[0]), source, flags=re.S)
    types = {}
    for m in re.finditer(r"^export type (\w+) = \{", text, re.M):
        close = matching(text, m.end() - 1)
        if close < 0 or re.match(r"\s*[&|]", text[close + 1 :]):
            continue  # a union or an intersection: not one plain object
        fields, lines = {}, text[m.end() : close]
        for a, b in split_top(re.sub(r"[;\n]", ",", lines)):
            field = re.match(r'\s*"?(\w+)"?(\?)?:(.*)$', lines[a:b], re.S)
            if field:
                last = field[1]
                fields[last] = bool(field[2]) or bool(re.search(r"\bnull\b", top_level(field[3])))
            elif lines[a:b].strip() and fields:  # a long union carried on to the next line
                fields[last] = fields[last] or bool(re.search(r"\bnull\b", top_level(lines[a:b])))
        types[m[1]] = fields
    return types


def top_level(kind: str) -> str:
    """A TypeScript type without what's inside its brackets: `Array<string | null>` isn't nullable."""
    while True:
        shorter = re.sub(r"<[^<>]*>|\{[^{}]*\}|\([^()]*\)|\[[^\[\]]*\]", "", kind)
        if shorter == kind:
            return kind
        kind = shorter


# The app's side.


def swift_types(source: str, file: str) -> list[dict]:
    """Each Decodable struct with the JSON keys it reads: {name, file, fields: {key: (needed, line)}}."""
    text, found = blank(source), []
    for m in re.finditer(r"\bstruct\s+(\w+)\s*(?:<[^{>]*>)?\s*:([^{]*)\{", text):
        if not re.search(r"\b(Codable|Decodable)\b", m[2]):
            continue
        end = matching(text, m.end() - 1)
        if end < 0:
            continue
        start = m.end()
        # Only this struct's own members: whatever is inside its brackets is blanked too.
        own = own_level(text[start:end])
        keys = coding_keys(source[start:end], text[start:end], own)
        decoder = re.search(r"\binit\s*\(\s*from\b", own)
        if decoder:
            opening = text.index("{", start + decoder.end())
            body = text[opening : matching(text, opening)]
            wanted = {}
            for k in re.finditer(r"\b(try[?!]?)\s+\w+\.(decode|decodeIfPresent)\(([^()]*?),\s*forKey:\s*\.(\w+)\)", body):
                needed = k[1] != "try?" and k[2] == "decode" and "Lossy" not in k[3]
                wanted[k[4]] = (needed, opening + k.start())
        else:
            wanted = {name: (needed, start + at) for name, needed, at in stored(own)}
            if keys is not None:
                wanted = {name: v for name, v in wanted.items() if name in keys}
        fields = {
            (keys or {}).get(name, name): (needed, line_of(source, at)) for name, (needed, at) in wanted.items()
        }
        found.append({"name": m[1], "file": file, "line": line_of(source, m.start()), "fields": fields})
    return found


def own_level(body: str) -> str:
    out, depth = [], 0
    for c in body:
        if c == "}":
            depth -= 1
        out.append(c if depth == 0 or c in "{}\n" else " ")
        if c == "{":
            depth += 1
    return "".join(out)


def coding_keys(source: str, text: str, own: str) -> dict[str, str] | None:
    m = re.search(r"\benum\s+CodingKeys\b[^{]*\{", own)
    if not m:
        return None
    keys = {}
    body = slice(m.end(), matching(text, m.end() - 1))
    for case in re.finditer(r"\bcase\s+([^\n;]+(?:,\s*\n[^\n;]+)*)", source[body]):
        for one in re.finditer(r'`?(\w+)`?(?:\s*=\s*"([^"]*)")?', case[1]):
            keys[one[1]] = one[2] or one[1]
    return keys


def stored(own: str) -> list[tuple[str, bool, int]]:
    """The struct's stored properties: name, whether decoding needs it, where it is."""
    properties = []
    for m in re.finditer(r"^([^\n{}]*?)\b(var|let)\s+([^\n]*)", own, re.M):
        before, keyword, rest = m[1], m[2], m[3]
        if re.search(r"\b(static|class|lazy|case|func)\b", before):
            continue
        # `var x: T { ... }` is computed, unless it only watches (`didSet`); those have no braces in our structs.
        rest = rest.split("}")[0]
        if "{" in rest and "=" not in rest.split("{")[0]:
            continue
        wrapped = "@" in before  # @Lossy and the like read a missing list as empty
        parts = [rest[a:b] for a, b in split_top(rest.split(";")[0])]
        kinds = [p.partition(":")[2] for p in parts]
        for i in range(len(kinds) - 2, -1, -1):  # var a, b: Int
            kinds[i] = kinds[i] or kinds[i + 1]
        for part, kind in zip(parts, kinds):
            name = re.match(r"\s*`?(\w+)`?\s*(:|$)", part)
            if not name or (keyword == "let" and "=" in part):
                continue
            # A default value doesn't help: Swift's own decoding still wants the key, unless it's optional.
            optional = kind.split("=")[0].strip().endswith("?") or re.match(r"\s*Optional<", kind)
            properties.append((name[1], not optional and not wrapped, m.start(2)))
    return properties


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare the iPhone app's API types with the server's.")
    parser.add_argument("--types", type=Path, default=ROOT / "web/src/lib/api.generated.ts")
    parser.add_argument("--swift", type=Path, default=ROOT / "ios/Delune/API")
    parser.add_argument("--verbose", action="store_true", help="also list what isn't compared")
    args = parser.parse_args()

    server = server_types(args.types.read_text(encoding="utf-8"))
    app = []
    for file in sorted(args.swift.rglob("*.swift")):
        shown = file.resolve()
        shown = shown.relative_to(ROOT) if shown.is_relative_to(ROOT) else file
        app += swift_types(file.read_text(encoding="utf-8"), str(shown))
    both = [t for t in app if t["name"] in server]
    if len(both) < 50:
        print(f"check-ios-api: only {len(both)} types matched. Has the format of {args.types} changed?")
        return 1

    broken, unsent = [], []
    for t in both:
        fields = server[t["name"]]
        sent = {k: nullable for key, nullable in fields.items() for k in (key, camel(key))}
        for key, (needed, line) in t["fields"].items():
            where = f"{t['file']}:{line}: {t['name']}.{key}"
            if key not in sent:
                (broken if needed else unsent).append(
                    f"{where} is needed by the app, but the server doesn't send it. Renamed or removed?"
                    if needed else f"{where} is optional in the app and the server doesn't send it."
                )
            elif sent[key] and needed:
                broken.append(f"{where} is needed by the app, but the server may send null. Make it optional in Swift.")
    for line in broken:
        print(line)
    if args.verbose:
        print("\n".join(unsent))
        names = sorted({t["name"] for t in app} - set(server))
        print(f"Not compared, no server type of that name ({len(names)}): {', '.join(names)}")
    if broken:
        print(f"{len(broken)} field{'s' * (len(broken) != 1)} would make the iPhone app fail to read the server's answer.")
        return 1
    note = f" {len(unsent)} optional field{'s' * (len(unsent) != 1)} never sent (--verbose lists them)." if unsent else ""
    print(f"iPhone and server types agree: {len(both)} compared, {len(app) - len(both)} not.{note}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
