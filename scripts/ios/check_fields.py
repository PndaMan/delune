#!/usr/bin/env python3
"""Compare what the iPhone app reads from the server with what the server sends.

  check_fields.py               Fail on a mismatch that would break a screen.
  check_fields.py --verbose     Also list what differs without breaking anything.
  check_fields.py --self-test   Plant mismatches in copies and check each is caught.

The server's side is web/src/lib/api.generated.ts, which CI keeps the same as the Rust types. The app's side
is every Decodable type in ios/Delune. Types pair up by name, by NAMES below, or because a field of one pair
holds them. It fails when the app
  - needs a field the server doesn't send, or a value where the server may send null (a Swift default
    doesn't help: only an optional, @Lossy or `decodeIfPresent` does)
  - reads another basic type than the server sends (string, number, bool, list, object)
  - can't read a value the server's enum has, and has no `unknown` to fall back on.

It can't see whether an endpoint returns the type the app expects, or a fraction sent to an Int: both are
just `number` in TypeScript.
"""
import argparse
import re
import sys
from collections import namedtuple
from pathlib import Path

sys.dont_write_bytecode = True  # no __pycache__ beside the scripts
from check_expects import closing, complain, mask

ROOT = Path(__file__).resolve().parents[2]
SERVER = "web/src/lib/api.generated.ts"
APP = "ios/Delune"

# The app's name for a server type, where it isn't the same.
NAMES = {
    "AccentChoice": "Accent",
    "ChatRoom": "RoomView",
    "Inbox": "Notifications",
    "LibraryHealthReport": "LibraryHealth",
    "LibraryHolding": "LibraryMatch",
    "PortMappingInfo": "PortMapping",
    "ReviewFaults": "ReviewReport",
    "ServerAddresses": "ServerSettings",
    "ServerError": "ApiError",
    "SessionDevice": "SessionInfo",
    "SharingDocument.Status": "SharingStatus",
    "SharingSummary": "SharingStatus",
    "SoulseekPortMapping": "SoulseekStatus",
    "SoulseekUpload": "Upload",
    "ThemeChoice": "Theme",
}
# Read with a plain JSONDecoder: their keys are the server's own snake_case. All others go through
# APIClient.decoder, which turns bit_depth into bitDepth.
PLAIN_KEYS = {"SharingDocument.Status"}

# Types in ios/Delune/API that can't be compared; one that is on no list gets a warning. Outside that folder
# they are the app's own storage, or another site's answers, and need no entry.
# From the server, but not in api.generated.ts:
NOT_GENERATED = {
    "APNsStatus", "Added", "AlbumHit", "AlbumInfo", "AlbumTrack", "ArtistAlbum", "ArtistHit", "ArtistInfo",
    "Artwork", "AvatarVersion", "Classification", "DetectedLayout", "Digest", "ImportOptions", "LastfmAccount",
    "LastfmConnect", "LibraryAlbum", "Lyrics", "MusicSearch", "NamingExample", "NamingOptions",
    "NamingPreviewAnswer", "NamingSettings", "NamingToken", "PairCode", "ServerSetup", "SetupCheck", "SetupLocked",
    "SetupStatus", "SourceInfo",
}
# The app's own: uploads kept on the phone, and helpers.
OWN = {"BackgroundUploads.Tag", "JSONValue", "Lossy", "Skipped", "UploadJob"}


# --- The server: a reader for the TypeScript ts-rs writes. Types are tuples, first item the kind.

class ServerTypes:
    WORDS = re.compile(r'\s*("[^"]*"|\w+|[{}<>()|,;:?=\[\]&])')

    def __init__(self, text):
        text = re.sub(r"/\*.*?\*/|//[^\n]*", "", text, flags=re.S)
        self.types = {}
        for m in re.finditer(r"^export type (\w+) =(.*?)(?=^export |\Z)", text, re.S | re.M):
            self.words, self.at = self.WORDS.findall(m[2]), 0
            self.types[m[1]] = self.union()
            if self.at != len(self.words):
                sys.exit(f"{SERVER}: can't read {m[1]} near {' '.join(self.words[self.at:self.at + 5])}")
        if not self.types:
            sys.exit(f"{SERVER}: no types found")

    def take(self, *wanted):
        if self.at < len(self.words) and self.words[self.at] in wanted:
            self.at += 1
            return True
        return False

    def union(self):
        self.take("|")
        parts = [self.single()]
        while self.take("|"):
            parts.append(self.single())
        return parts[0] if len(parts) == 1 else ("union", parts)

    def single(self):
        word = self.words[self.at]
        self.at += 1
        if word == "{":
            fields = {}
            while not self.take("}"):
                name, optional = self.words[self.at].strip('"'), self.words[self.at + 1] == "?"
                self.at += 3 if optional else 2
                fields[name] = ("union", [self.union(), ("null",)]) if optional else self.union()
                self.take(",", ";")
            return ("object", fields)
        if word.startswith('"'):
            return ("literal", word.strip('"'))
        if word in ("string", "number", "boolean", "null"):
            return (word,)
        if self.take("<"):
            inner = [self.union()]
            while self.take(","):
                inner.append(self.union())
            self.take(">")
            return ("array", inner[0]) if word == "Array" else ("any",)
        return ("name", word) if word[0].isupper() else ("any",)

    def options(self, kind):
        """What a value can be: names looked up, unions flattened."""
        if kind[0] == "union":
            return [o for part in kind[1] for o in self.options(part)]
        if kind[0] == "name":
            return self.options(self.types.get(kind[1], ("any",)))
        return [kind]


# --- The app: enough of Swift to know what a Decodable type reads.

Read = namedtuple("Read", "key type optional line")  # `type` is Swift's, None when any value will do


class SwiftType:
    def __init__(self, name, kind, inherits, file, line):
        self.name, self.kind, self.inherits, self.file, self.line = name, kind, inherits, file, line
        self.reads = []          # a struct's fields
        self.cases = set()       # a string enum's raw values
        self.events = {}         # an enum told apart by a tag: {tag value: its fields}
        self.falls_back = False  # reads a value it doesn't know as something else
        self.opaque = False      # its init(from:) is beyond this script


def split_top(text, separator=","):
    parts, depth, start = [], 0, 0
    for i, c in enumerate(text):
        depth += (c in "([{<") - (c in ")]}>")
        if c == separator and not depth:
            parts.append(text[start:i])
            start = i + 1
    return parts + [text[start:]]


class AppTypes:
    def __init__(self, files):
        """`files` is {path: text}."""
        self.types = {}
        self.extensions = []
        for path, text in files.items():
            self.read_file(path, text)
        for name, inherits, body in self.extensions:
            if name in self.types:
                self.types[name].inherits |= inherits
                self.read_body(self.types[name], *body)

    def read_file(self, path, text):
        code = mask(text)
        found = []
        for m in re.finditer(r"\b(struct|enum|class|actor|extension)\s+([A-Z][\w.]*)([^{}]*)\{", code):
            end = closing(code, m.end() - 1)
            outer = next((name for a, b, name in reversed(found) if a < m.start() < b), None)
            name = f"{outer}.{m[2]}" if outer else m[2]
            found.append((m.end(), end, name))
            inherits = set(re.findall(r"\w+", m[3].partition(" where ")[0]))
            if m[1] == "extension":
                self.extensions.append((name, inherits, (text, code, m.end(), end)))
                continue
            kind = SwiftType(name, m[1], inherits, path, text.count("\n", 0, m.start()) + 1)
            self.types[name] = kind
            self.read_body(kind, text, code, m.end(), end)

    def read_body(self, kind, text, code, start, end):
        # The type's own lines: what's inside nested braces is blanked.
        own, i = [], start
        while i < end:
            if code[i] == "{":
                close = closing(code, i)
                own.append("{" + re.sub(r"[^\n]", " ", code[i + 1:close]) + "}")
                i = close
            else:
                own.append(code[i])
            i += 1
        own = "".join(own)
        line_at = lambda offset: text.count("\n", 0, start + offset) + 1

        if kind.kind == "enum":
            kind.cases |= {raw for _, raw in self.enum_cases(own, text[start:end])}
        keys = {}
        for m in re.finditer(r"\benum\s+(\w+)\s*:[^{]*\bCodingKey\b[^{]*\{", code[start:end]):
            a, b = start + m.end(), closing(code, start + m.end() - 1)
            keys[m[1]] = dict(self.enum_cases(code[a:b], text[a:b]))
        custom = re.search(r"\binit\(from\s+\w+\s*:[^{]*\{", own)
        if custom:
            a = start + custom.end()
            kind.reads = []
            self.read_init(kind, text, a, closing(code, a - 1), {k: v for names in keys.values() for k, v in names.items()})
            return
        if kind.reads or kind.opaque or kind.kind == "enum":
            return  # read already, and this is an extension
        for m in re.finditer(r"(?:^|;)[ \t]*((?:@\w+\s+)*)((?:(?:private|fileprivate|public|internal|nonisolated)(?:\(set\))?\s+)*)"
                             r"(var|let)\s+([^;\n]+)", own, re.M):
            if "{" in m[4].partition("=")[0]:
                continue  # computed
            for part in split_top(m[4]):
                p = re.match(r"\s*`?(\w+)`?\s*(?::\s*([^=]+?)\s*)?(=|$)", part)
                if not p or m[3] == "let" and p[3]:
                    continue  # a `let` with a value is never decoded
                key = p[1] if "CodingKeys" not in keys else keys["CodingKeys"].get(p[1])
                if key:
                    lossy, other = "@Lossy" in m[1], m[1].replace("@Lossy", "").strip()
                    swift = None if other else f"Lossy<{p[2]}>" if lossy else p[2]
                    optional = lossy or bool(swift and swift.endswith("?"))
                    kind.reads.append(Read(key, swift, optional, line_at(m.start(4))))

    @staticmethod
    def enum_cases(own, text):
        """(name, raw value) of each `case a, b = "c"`. `own` is `text` with strings and nested code masked."""
        for m in re.finditer(r"\bcase[ \t]+([\w`][^\n;]*)", own):
            for part in split_top(text[m.start(1):m.end(1)].partition("//")[0]):
                p = re.match(r'\s*`?(\w+)`?\s*(?:=\s*"([^"]*)")?', part)
                if p:
                    yield p[1], p[2] or p[1]

    DECODE = re.compile(r"(try[?!]?)\s*\w+\.(decode|decodeIfPresent)\(\s*([^()]+?)\.self\s*,\s*forKey:\s*\.(\w+)\s*\)")

    def read_init(self, kind, text, start, end, keys):
        body = text[start:end]

        def reads(a, b):
            for m in self.DECODE.finditer(text, a, b):
                swift = None if m[1] == "try?" else m[3]
                optional = m[1] == "try?" or m[2] == "decodeIfPresent" or m[3].startswith("Lossy<")
                yield Read(keys.get(m[4], m[4]), swift, optional, text.count("\n", 0, m.start()) + 1)

        if kind.kind == "enum":
            kind.falls_back = "??" in body or bool(re.search(r"\bdefault\s*:", body))
            tags = list(re.finditer(r'\bcase\s+("[^\n:]*")\s*:|\bdefault\s*:', body))
            for m, after in zip(tags, tags[1:] + [None]):
                for tag in re.findall(r'"([^"]*)"', m[1] or ""):
                    kind.events[tag] = list(reads(start + m.end(), start + after.start() if after else end))
            kind.opaque = not kind.events and "String" not in kind.inherits
        else:
            kind.reads = list(reads(start, end))
            kind.opaque = not kind.reads

    def find(self, name, inside):
        """The type `name` means when written inside the type `inside`."""
        while inside:
            if f"{inside}.{name}" in self.types:
                return self.types[f"{inside}.{name}"]
            inside = inside.rpartition(".")[0]
        return self.types.get(name)


# --- The comparison.

NUMBERS = re.compile(r"U?Int(8|16|32|64)?|Double|Float|CGFloat")


def camel(key):
    """JSONDecoder's convertFromSnakeCase."""
    first, *rest = key.strip("_").split("_")
    return first + "".join(word.capitalize() for word in rest)


class Check:
    def __init__(self, server, app):
        self.server, self.app = server, app
        self.breaks, self.never_sent, self.dropped = [], [], []
        self.unread = {}  # by server type: the fields none of the app's types for it read
        self.pairs = {}
        self.queue = []
        for name, kind in app.types.items():
            twin = NAMES.get(name, name)
            if twin in server.types and self.decodable(kind):
                self.pair(kind, twin)
        while self.queue:
            self.compare(*self.queue.pop())

    @staticmethod
    def decodable(kind):
        return kind.kind in ("struct", "enum") and bool(kind.inherits & {"Decodable", "Codable"})

    def pair(self, kind, twin):
        if (kind.name, twin) not in self.pairs:
            self.pairs[kind.name, twin] = kind
            self.queue.append((kind, twin))

    def fail(self, kind, line, message):
        self.breaks.append((kind.file, line, message))

    def compare(self, kind, twin):
        options = self.server.options(("name", twin))
        if kind.opaque:
            return
        if kind.kind == "enum" and not kind.events:
            # By its name alone it may only be shown or sent, so a gap doesn't break a screen; as a field it does.
            self.compare_enum(kind, kind.line, kind.name, options, kind, True)
        elif kind.events:
            for option in options:
                tag = next((f[1] for f in option[1].values() if f[0] == "literal"), None) if option[0] == "object" else None
                if tag in kind.events:
                    self.compare_fields(kind, f"{kind.name} {tag}", kind.events[tag], option[1], twin)
                elif tag and not kind.falls_back:
                    self.fail(kind, kind.line, f'{kind.name} can\'t read "{tag}", which the server sends')
        elif options[0][0] == "object":
            self.compare_fields(kind, kind.name, kind.reads, options[0][1], twin)
        else:
            self.fail(kind, kind.line, f"{kind.name} is an object in the app, not on the server")

    def compare_fields(self, kind, label, reads, fields, twin):
        sent = {key if kind.name in PLAIN_KEYS else camel(key): key for key in fields}
        for read in reads:
            where = f"{label}.{read.key}"
            if read.key not in sent:
                if read.optional:
                    self.never_sent.append(where)
                else:
                    self.fail(kind, read.line, f"{where} is required, but the server's {twin} doesn't have it")
                continue
            options = self.server.options(fields[sent[read.key]])
            if ("null",) in options and not read.optional:
                self.fail(kind, read.line, f"{where} is required, but the server's {twin}.{sent[read.key]} can be null")
            if read.type:
                self.compare_value(kind, read.line, where, read.type, fields[sent[read.key]])
        read = {r.key for r in reads}
        unread = {key for name, key in sent.items() if name not in read and fields[key][0] != "literal"}
        name = twin if kind.kind == "struct" else label
        self.unread[name] = self.unread.get(name, unread) & unread

    def compare_value(self, kind, line, where, swift, value, lossy=False):
        swift = swift.strip().rstrip("?!").strip()
        if swift.startswith("Lossy<"):
            swift, lossy = swift[6:-1], True
            swift = swift if swift.startswith("[") else f"[{swift}]"
        options = [o for o in self.server.options(value) if o != ("null",)]
        sent = {"string" if o[0] == "literal" else o[0] for o in options}
        if len(sent) != 1 or "any" in sent:
            return
        sent = sent.pop()
        named = None
        if swift.startswith("["):
            wants = "object" if len(split_top(swift[1:-1], ":")) > 1 else "array"
        elif swift in ("String", "URL", "Substring"):
            wants = "string"
        elif swift == "Bool":
            wants = "boolean"
        elif NUMBERS.fullmatch(swift):
            wants = "number"
        else:
            named = self.app.find(swift, kind.name)
            if named is None or named.opaque:
                return
            raw = named.inherits & {"Int", "Int64"}
            wants = "object" if named.kind == "struct" or named.events else "number" if raw else "string"
        if wants != sent:
            self.fail(kind, line, f"{where} reads {article(wants)}, but the server sends {article(sent)}")
        elif wants == "array":
            self.compare_value(kind, line, f"{where}[]", swift[1:-1], options[0][1], lossy)
        elif named and wants == "string":
            self.compare_enum(kind, line, where, options, named, lossy)
        elif named and value_name(value):
            self.pair(named, value_name(value))

    def compare_enum(self, kind, line, where, options, enum, lossy):
        missing = [o[1] for o in options if o[0] == "literal" and o[1] not in enum.cases]
        if not missing or enum.falls_back:
            return
        words = ", ".join(f'"{m}"' for m in missing)
        if lossy:
            self.dropped.append(f"{where}: {words}")
        else:
            self.fail(kind, line, f"{where} can't read {words}, which the server's enum has: {enum.name} has no fallback")

    def skipped(self):
        """Decodable types not compared: (from the server but not generated, the app's own, new)."""
        compared = {name for name, _ in self.pairs}
        lists = [], [], []
        for name, kind in self.app.types.items():
            if name in compared or not self.decodable(kind) or kind.kind == "enum" and not (kind.events or kind.opaque):
                continue
            outermost = name.partition(".")[0]
            if name in NOT_GENERATED or outermost in NOT_GENERATED:
                lists[0].append(name)
            elif name in OWN or outermost in OWN or not kind.file.startswith(f"{APP}/API/"):
                lists[1].append(name)
            else:
                lists[2].append(name)
        return lists


def value_name(value):
    names = [v[1] for v in (value[1] if value[0] == "union" else [value]) if v[0] == "name"]
    return names[0] if len(names) == 1 else None


def article(kind):
    return {"object": "an object", "array": "a list", "boolean": "a bool"}.get(kind, f"a {kind}")


def load(root):
    server = ServerTypes((root / SERVER).read_text())
    files = {str(p.relative_to(root)): p.read_text() for p in sorted((root / APP).rglob("*.swift"))}
    if not files:
        sys.exit(f"No Swift files in {APP}")
    return server, AppTypes(files)


def report(check, verbose):
    not_generated, own, new = check.skipped()
    print(f"Compared {len(check.pairs)} of the app's types with the server's ({SERVER}).")
    print(f"Not compared, {len(not_generated)} the server doesn't generate: {', '.join(sorted(not_generated))}")
    print(f"Not compared, {len(own)} of the app's own: {', '.join(sorted(own))}")
    for text, items in (("The app looks for these, the server never sends them", check.never_sent),
                        ("The app doesn't know these values and does without", check.dropped)):
        if items:
            print(f"{text}: {', '.join(items)}")
    if verbose:
        print(f"The server sends these, the app doesn't read them: "
              + ", ".join(f"{name}.{key}" for name in sorted(check.unread) for key in sorted(check.unread[name])))
    for name in new:
        kind = check.app.types[name]
        complain(kind.file, kind.line, f"{name} isn't compared with anything. Add it to NAMES (or to a list of "
                                       "skipped types) in scripts/ios/check_fields.py", "warning")
    for problem in check.breaks:
        complain(*problem)
    if check.breaks:
        sys.exit(1)
    print("Nothing the app reads would break.")


SELF_TEST_SERVER = """
/** A comment with { braces. */
export type Album = {
  id: number
  /**
   * Bits: 16 or 24.
   */
  bit_depth: number | null
  title: string
  state: State
  tracks: Array<Track>
  tags: Array<Tag>
  link: Link | null
  kept: number
}

export type Event =
  | { type: "found"; item: Album }
  | {
      type: "done"
      found_count: number
    }

export type Link = { url: string }

export type State =
  | "ready"
  | "not-ready"

export type Tag = "a" | "b"

export type Track = { title: string; secs: number }
"""
SELF_TEST_APP = """
struct Album: Codable, Sendable {
    var id: Int  // { a brace in a comment
    var bitDepth: Int?
    var name = "", state: State
    var tracks: [Track]
    @Lossy var tags: [Tag]
    var link: Anchor?
    var kept: Int = 0
    let made: Int = 1
    static var count: Int = 0
    var label: String { "\\(id) {" }

    enum CodingKeys: String, CodingKey { case id, bitDepth, name = "title", state, tracks, tags, link, kept }
    struct Anchor: Codable { var url: URL }
}
enum State: String, Codable { case ready, notReady = "not-ready" }
enum Tag: String, Codable { case a, b }
struct Track: Decodable {
    var title: String
    var secs: Double
}
extension Track {
    enum Keys: String, CodingKey { case title, length = "secs" }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        title = try c.decode(String.self, forKey: .title)
        secs = try c.decodeIfPresent(Double.self, forKey: .length) ?? 0
    }
}
enum Event: Decodable {
    case found(Album), done(Int)
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        switch try c.decode(String.self, forKey: .type) {
        case "found": self = .found(try c.decode(Album.self, forKey: .item))
        case "done": self = .done(try c.decode(Int.self, forKey: .foundCount))
        }
    }
}
"""
# (what changes, on which side, from, to, what the check says; None: nothing breaks)
SELF_TEST = [
    ("nothing", "server", "", "", None),
    ("a field goes", "server", "  title: string\n  state", "  state", "Album.title is required, but"),
    ("a field is renamed", "server", "found_count", "count", "Event done.foundCount is required, but"),
    ("a field becomes nullable", "server", "id: number", "id: number | null", "Album.id is required, but"),
    ("a default doesn't help with null", "server", "kept: number", "kept: number | null", "Album.kept is required, but"),
    ("a field becomes optional", "server", "id: number", "id?: number", "Album.id is required, but"),
    ("an optional field goes", "server", "  bit_depth: number | null\n", "", None),
    ("a lossy list goes", "server", "  tags: Array<Tag>\n", "", None),
    ("decodeIfPresent takes null", "server", "secs: number", "secs: number | null", None),
    ("a number becomes a string", "server", "id: number", "id: string", "Album.id reads a number, but the server sends a string"),
    ("a list becomes one", "server", "Array<Track>", "Track", "Album.tracks reads a list, but the server sends an object"),
    ("a type changes inside a list", "server", "Array<Track>", "Array<string>", "Album.tracks[] reads an object, but"),
    ("a nested type changes", "server", "{ url: string }", "{ url: boolean }", "Album.Anchor.url reads a string, but"),
    ("an enum gains a value", "server", '| "ready"', '| "ready" | "new"', 'Album.state can\'t read "new"'),
    ("an enum in a lossy list gains one", "server", '"a" | "b"', '"a" | "b" | "c"', None),
    ("an event is added", "server", '| { type: "found"', '| { type: "new" } | { type: "found"', 'Event can\'t read "new"'),
    ("the app needs more", "app", "var url: URL", "var url: URL; var year: Int", "Album.Anchor.year is required, but"),
    ("the app may want more", "app", "var url: URL", "var url: URL; var year: Int?", None),
    ("a key in the wrong case", "app", 'name = "title"', 'name = "Title"', "Album.Title is required, but"),
]


def self_test():
    failed = 0
    for what, side, old, new, wanted in SELF_TEST:
        server, app = SELF_TEST_SERVER, SELF_TEST_APP
        if old not in (server if side == "server" else app):
            sys.exit(f"{what}: nothing to change")
        if side == "server":
            server = server.replace(old, new, 1)
        else:
            app = app.replace(old, new, 1)
        breaks = [message for _, _, message in Check(ServerTypes(server), AppTypes({"App.swift": app})).breaks]
        if len(breaks) != (wanted is not None) or wanted and wanted not in breaks[0]:
            failed += 1
            print(f"{what}: wanted {wanted}, got {breaks}")
    if failed:
        sys.exit(1)
    print(f"{len(SELF_TEST)} cases pass")


if __name__ == "__main__":
    options = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    options.add_argument("--verbose", action="store_true")
    options.add_argument("--self-test", action="store_true")
    options = options.parse_args()
    if options.self_test:
        self_test()
    else:
        report(Check(*load(ROOT)), options.verbose)
