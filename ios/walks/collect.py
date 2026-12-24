#!/usr/bin/env python3
"""Turns a finished run into what's worth keeping: each walk's screenshots, UI trees and video under its own
name, timings.json, and a summary for the run's page.

    python3 collect.py <result.xcresult> <walks data folder> <output folder> [summary.md]
"""

import json
import re
import shutil
import subprocess
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def xcresult(*command):
    return subprocess.run(["xcrun", "xcresulttool", *map(str, command)], check=True, capture_output=True, text=True).stdout


def attachments(bundle, out):
    """Every attachment, as <walk>/<step>.<ext>. Returns the timings among them."""
    raw = out / "raw"
    xcresult("export", "attachments", "--path", bundle, "--output-path", raw)
    timings = []
    for test in json.loads((raw / "manifest.json").read_text()):
        walk = re.sub(r"\W+", "", test["testIdentifier"].split("/")[-1])
        folder = out / walk
        folder.mkdir(exist_ok=True)
        for item in test["attachments"]:
            source = raw / item["exportedFileName"]
            if not source.exists():
                continue
            # Xcode adds an index and an id to the name it was given.
            name = Path(item.get("suggestedHumanReadableName") or source.name)
            stem = re.sub(r"_\d+_[0-9A-F-]{36}$", "", name.stem)
            stem = re.sub(r"[^\w .-]+", "-", stem)[:80]
            target = folder / f"{stem}{source.suffix or name.suffix}"
            n = 2
            while target.exists():
                target = folder / f"{stem}-{n}{source.suffix or name.suffix}"
                n += 1
            shutil.move(source, target)
            if stem == "timings":
                timings += json.loads(target.read_text())
                target.unlink()
    shutil.rmtree(raw)
    with ThreadPoolExecutor(3) as pool:
        list(pool.map(shrink, [p for p in out.rglob("*") if p.suffix.lower() in (".mp4", ".mov")]))
    return timings


def shrink(video):
    """Xcode's recordings are ten times the size anyone needs to see what happened."""
    small = video.with_suffix(".small.mp4")
    try:
        subprocess.run(["avconvert", "--source", video, "--output", small, "--preset", "PresetMediumQuality"],
                       check=True, capture_output=True, timeout=90)
        if 0 < small.stat().st_size < video.stat().st_size:
            small.replace(video.with_suffix(".mp4"))
            if video.suffix != ".mp4":
                video.unlink()
    except (subprocess.SubprocessError, OSError) as problem:
        print(f"Kept {video.name} as it was: {problem}")
    small.unlink(missing_ok=True)


def compact(tree):
    """The UI tree's elements that say something, one a line."""
    out = []
    for line in tree.splitlines():
        found = re.match(r"\s*(?:→)?\s*(\w+), 0x\w+, (.*)", line)
        said = found and re.findall(r"(?:identifier|label|value|title): .*", found[2])
        if said and (not out or out[-1] != f"{found[1]} {said[0]}"):
            out.append(f"{found[1]} {said[0]}")
    # A sheet comes after what's under it, and the keyboard's keys say nothing.
    return "\n".join([line for line in out if not line.startswith("Key ")][-90:])


def show_failures(out, failures):
    """Prints what was on screen at the end of each failed walk, so the run's log is enough to see why."""
    for walk in sorted({re.sub(r"\W+", "", f.get("testName", "")) for f in failures}):
        trees = sorted((out / walk).glob("*-tree*"))
        for tree in trees[-2:]:
            print(f"::group::{walk}, {tree.stem}")
            print(compact(tree.read_text(errors="replace")))
            print("::endgroup::")


def catalogue_load(log):
    """How hard the stub catalogue was asked: delune spaces its questions, so a busy minute makes search wait."""
    if not log.exists():
        return ""
    minutes = Counter(re.findall(r" (\d\d:\d\d):\d\d\] \"GET /", log.read_text(errors="replace")))
    busiest = minutes.most_common(1)
    return f"The catalogue was asked {sum(minutes.values())} times, {busiest[0][1]} in its busiest minute." if busiest else ""


def redact(out, data):
    """Nothing here matters once the runner is gone, but no key belongs in a public artifact."""
    env = data / "walk.env"
    secrets = [line.split("=", 1)[1] for line in (env.read_text().splitlines() if env.exists() else [])
               if re.match(r"\w+_(TOKEN|PASSWORD)=", line)]
    for path in out.rglob("*"):
        if path.is_file() and path.suffix in (".log", ".txt", ".json", ".ips", ".md"):
            text = path.read_bytes()
            for secret in secrets:
                text = text.replace(secret.encode(), b"<hidden>")
            path.write_bytes(text)


def main():
    bundle, data, out = map(Path, sys.argv[1:4])
    out.mkdir(parents=True, exist_ok=True)
    lines = ["## Walks", ""]
    timings, failures = [], []
    if bundle.exists():
        timings = attachments(bundle, out)
        summary = json.loads(xcresult("get", "test-results", "summary", "--path", bundle))
        failures = summary.get("testFailures") or []
        lines.append(f"{summary.get('passedTests', 0)} passed, {summary.get('failedTests', 0)} failed "
                     f"on {', '.join(d['device']['deviceName'] + ' ' + d['device']['osVersion'] for d in summary.get('devicesAndConfigurations', []))}")
        if failures:
            lines += ["", "| Walk | What went wrong |", "| --- | --- |"]
            for failure in failures:
                text = " ".join(failure.get("failureText", "").split()).replace("|", "\\|")
                lines.append(f"| {failure.get('testName', '')} | {text[:400]} |")
    else:
        lines.append("The walks never ran: see the logs.")
    if timings:
        lines += ["", "| Walk | What | Took | Budget | Ended |", "| --- | --- | ---: | ---: | --- |"]
        for t in timings:
            walk = re.sub(r"^-\[\w+ (\w+)\]$", r"\1", t["walk"])
            over = " ⚠️" if t["seconds"] > t["budget"] else ""
            lines.append(f"| {walk} | {t['what']} | {t['seconds']:.1f} s{over} | {t['budget']:.0f} s | {t['ended']} |")
    lines += ["", catalogue_load(data / "logs" / "catalogue.log")]
    (out / "timings.json").write_text(json.dumps(timings, indent=2))
    (out / "summary.md").write_text("\n".join(lines) + "\n")
    logs = data / "logs"
    if logs.exists():
        shutil.copytree(logs, out / "logs", dirs_exist_ok=True, ignore=shutil.ignore_patterns("pids"))
    redact(out, data)
    show_failures(out, failures)
    if len(sys.argv) > 4:
        with open(sys.argv[4], "a") as page:
            page.write((out / "summary.md").read_text())


if __name__ == "__main__":
    main()
