#!/usr/bin/env python3
"""Which demo screens CI photographs, from ios/screens.json and the SCREENS lists in ios.yml.

  screens.py check          Fail if a screen in SCREENS, LIGHT_SCREENS or REAL_SCREENS has no entry in
                            ios/screens.json, or the manifest names a screen that isn't shot or a group
                            that doesn't exist.
  screens.py select [all]   Read changed paths (one per line) from stdin and print GitHub outputs:
                            ios=true|false, screens=<names>, light=<names>, real=<names>. With `all`,
                            every screen.

A change to shared code (the manifest's "shared" prefixes), or to a file under ios/Delune/ that no screen
claims, shoots every screen. Files under ios/ that no screen uses (tests, README) shoot none.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github/workflows/ios.yml"
MANIFEST = ROOT / "ios/screens.json"


def workflow_list(name):
    m = re.search(rf"^\s+{name}: (.+)$", WORKFLOW.read_text(), re.M)
    if not m:
        sys.exit(f"{name} not found in {WORKFLOW}")
    return m[1].split()


def load():
    manifest = json.loads(MANIFEST.read_text())
    groups = manifest.get("groups", {})

    def expand(paths, seen=()):
        out = []
        for p in paths:
            if p.startswith("@"):
                name = p[1:]
                if name not in groups or name in seen:
                    sys.exit(f"ios/screens.json: unknown or circular group {p}")
                out += expand(groups[name], seen + (name,))
            else:
                out.append(p)
        return out

    screens = {name: expand(paths) for name, paths in manifest["screens"].items()}
    return manifest["shared"], screens


def matches(path, prefix):
    return path == prefix or (prefix.endswith("/") and path.startswith(prefix))


def check():
    _, screens = load()
    dark, light = workflow_list("SCREENS"), workflow_list("LIGHT_SCREENS")
    errors = [f"{s} is in SCREENS but not in ios/screens.json" for s in dark if s not in screens]
    errors += [f"{s} is in LIGHT_SCREENS but not in SCREENS" for s in light if s not in dark]
    errors += [f"{s} is in REAL_SCREENS but not in {'LIGHT_SCREENS' if s.endswith('-light') else 'SCREENS'}"
               for s in workflow_list("REAL_SCREENS") if s.removesuffix("-light") not in (light if s.endswith("-light") else dark)]
    errors += [f"ios/screens.json lists {s}, which SCREENS doesn't shoot" for s in screens if s not in dark]
    for name, paths in screens.items():
        errors += [f"{name}: {p} doesn't exist" for p in paths if not (ROOT / p).exists()]
    for e in errors:
        print(f"::error file=ios/screens.json::{e}")
    if errors:
        sys.exit(1)
    print(f"{len(dark)} screens, {len(light)} light, all in ios/screens.json")


def select(everything):
    shared, screens = load()
    dark, light = workflow_list("SCREENS"), workflow_list("LIGHT_SCREENS")
    changed = [] if everything else [line.strip() for line in sys.stdin if line.strip()]
    ios = everything or any(p.startswith("ios/") or any(matches(p, s) for s in shared) for p in changed)
    if everything or any(any(matches(p, s) for s in shared) for p in changed):
        picked = set(dark)
    else:
        picked = set()
        for p in changed:
            hit = {name for name, paths in screens.items() if any(matches(p, q) for q in paths)}
            if not hit and p.startswith("ios/Delune/"):
                hit = set(dark)
            picked |= hit
    print(f"ios={'true' if ios else 'false'}")
    print("screens=" + " ".join(s for s in dark if s in picked))
    print("light=" + " ".join(s for s in light if s in picked))
    print("real=" + " ".join(s for s in workflow_list("REAL_SCREENS") if s.removesuffix("-light") in picked))


if __name__ == "__main__":
    cmd = sys.argv[1:2]
    if cmd == ["check"]:
        check()
    elif cmd == ["select"]:
        select(sys.argv[2:3] == ["all"])
    else:
        sys.exit(__doc__)
