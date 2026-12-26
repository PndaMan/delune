#!/usr/bin/env python3
"""Before and after pictures of the iPhone screens a pull request changes: pictures.py <shots> <out>

<shots> holds what the iOS workflow drew for this pull request. "Before" is the same screen on main, and no Mac
draws it: walking back from the pull request's base commit, it's the newest picture made by a full run on main or
by the pull request merged in that commit.

Writes one WebP per changed screen to <out>, before and after side by side with what changed outlined, and
comment.md, where {pictures} stands for wherever the WebPs end up. Needs Pillow, gh, GH_TOKEN and GITHUB_REPOSITORY.
"""
import functools
import json
import os
import subprocess
import sys
import tempfile
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ARTIFACT = "ios-screenshots"
MARK = "<!-- delune-pictures -->"
# Pictures are compared at a third of their size, one pixel per point, which evens out the dithering in glass and
# gradients. A pixel counts when a colour is off by more than OFF; a screen when more than FEW pixels do.
SCALE, OFF, FEW = 3, 20, 40
# Runs of the same code differ by up to this share of the screen: the times in a chat, the edge of some glass.
SMALL = 0.0006
# These differ by more than that from run to run: progress, spinners, a toast caught earlier or later, glass.
TIMED = {"artist-concerts", "components", "cover-states", "identify", "inbox-empty", "message-failed",
         "playlist-import-listener", "review-deleted", "review-light", "search-fetch-with", "soulseek-uploads"}
# Changes are gathered in squares of this many points.
CELL = 8
# More boxes than this on one picture, as when a new row pushes the rest down, and one goes round them all.
MOST = 6
# GitHub takes 65,536 characters, and a phone won't load a hundred pictures. The artifact has them all.
SHOWN, FOLDED = 20, 60


def api(path):
    return json.loads(subprocess.run(["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/{path}"],
                                     check=True, stdout=subprocess.PIPE).stdout)


# Finding "before"

def sources(base):
    """(label, artifact) for main's pictures, newest first, going back from the commit `base`."""
    on_main, by_head = {}, {}
    for page in (1, 2, 3):
        for artifact in api(f"actions/artifacts?name={ARTIFACT}&per_page=100&page={page}")["artifacts"]:
            run = artifact["workflow_run"]
            # A fork can call its branch main.
            if artifact["expired"] or run["head_repository_id"] != run["repository_id"]:
                continue
            # Newest first, so the first one found for a commit is its last run.
            (on_main if run["head_branch"] == "main" else by_head).setdefault(run["head_sha"], artifact)
    merged = {}
    for page in (1, 2):
        for pull in api(f"pulls?state=closed&base=main&sort=updated&direction=desc&per_page=100&page={page}"):
            if pull["merged_at"]:
                merged[pull["merge_commit_sha"]] = pull
    for commit in api(f"commits?sha={base}&per_page=100"):
        sha = commit["sha"]
        if sha in on_main:
            yield "main", on_main[sha]
        elif sha in merged and merged[sha]["head"]["sha"] in by_head:
            yield f"PR {merged[sha]['number']}", by_head[merged[sha]["head"]["sha"]]


def find_before(wanted, base, folder):
    """Fills `folder` with main's picture of each screen in `wanted`. Returns the sources it used."""
    missing, used = set(wanted), []
    for label, artifact in sources(base):
        if not missing:
            break
        with tempfile.TemporaryFile() as file:
            subprocess.run(["gh", "api", f"repos/{os.environ['GITHUB_REPOSITORY']}/actions/artifacts/{artifact['id']}/zip"],
                           check=True, stdout=file)
            with zipfile.ZipFile(file) as pictures:
                names = {name.removesuffix(".png") for name in pictures.namelist()} & missing
                for name in names:
                    (folder / f"{name}.png").write_bytes(pictures.read(f"{name}.png"))
        print(f"{label}: {len(names)} of the {len(missing)} still to find")
        missing -= names
        if names:
            used.append(label)
    return used


# Comparing

def points(path):
    return Image.open(path).convert("RGB").reduce(SCALE)


def over(channels):
    """White where any of these is more than OFF."""
    return functools.reduce(ImageChops.lighter, channels).point(lambda value: 255 if value > OFF else 0)


def difference(before, after):
    """The share of the screen that changed, and boxes around where, in points."""
    if before.size != after.size:
        return 1.0, []
    if not over(ImageChops.difference(before, after).split()).getbbox():
        return 0.0, []
    # How far each colour is outside what's within a point of it in the other picture, so text drawn a hair
    # lower isn't a change. Both ways round, or a thing that vanished between two others would be missed.
    beyond = []
    for one, other in ((before, after), (after, before)):
        darkest, lightest = other.filter(ImageFilter.MinFilter(3)), other.filter(ImageFilter.MaxFilter(3))
        beyond += ImageChops.subtract(one, lightest).split() + ImageChops.subtract(darkest, one).split()
    mask = over(beyond)
    count = mask.histogram()[255]
    if count <= FEW:
        return 0.0, []
    squares = mask.reduce(CELL)
    cells = {(at % squares.width, at // squares.width) for at, value in enumerate(squares.tobytes()) if value}
    boxes = []
    while cells:
        # Everything within two squares of each other is one change, so a word gets one box.
        found = [cells.pop()]
        for x, y in found:
            near = {(x + dx, y + dy) for dx in range(-2, 3) for dy in range(-2, 3)} & cells
            cells -= near
            found += near
        xs, ys = [x for x, _ in found], [y for _, y in found]
        boxes.append((min(xs) * CELL, min(ys) * CELL, (max(xs) + 1) * CELL, (max(ys) + 1) * CELL))
    if len(boxes) > MOST:
        lefts, tops, rights, bottoms = zip(*boxes)
        boxes = [(min(lefts), min(tops), max(rights), max(bottoms))]
    return count / (mask.width * mask.height), boxes


def side_by_side(before, after, boxes, path):
    """Before and after in one picture, so a phone shows the pair across its whole width."""
    size, gap, top = 1.5, 16, 34
    width, height = round(after.width / SCALE * size), round(after.height / SCALE * size)
    sheet = Image.new("RGB", (width * 2 + gap, height + top), "#6e7681")
    draw = ImageDraw.Draw(sheet)
    font = ImageFont.load_default(20)
    for x, title, picture in ((0, "Before", before), (width + gap, "After", after)):
        draw.text((x + 10, 5), title, "white", font)
        if picture:
            sheet.paste(picture.convert("RGB").resize((width, height), Image.Resampling.LANCZOS), (x, top))
        else:
            draw.text((x + 10, top + 10), "New screen", "white", font)
    for left, upper, right, lower in boxes:
        draw.rounded_rectangle([width + gap + left * size - 4, top + upper * size - 4,
                                min(width + gap + right * size + 4, sheet.width - 1), min(top + lower * size + 4, sheet.height - 1)],
                               8, outline="#ff2d95", width=3)
    sheet.save(path, quality=82, method=4)


# The comment

def comment(changed, small, timed, compared, used, artifact_url):
    def pictures(names):
        return "\n\n".join(f'**{name}**\n<img src="{{pictures}}/{name}.webp" alt="{name}, before and after">' for name in names)

    def folded(title, names):
        if not names:
            return []
        rest = f"\n\nAlso {', '.join(names[FOLDED:])}." if len(names) > FOLDED else ""
        return [f"<details><summary>{title} ({len(names)})</summary>\n\n{pictures(names[:FOLDED])}{rest}\n\n</details>"]

    title = f"{len(changed)} of {compared} iPhone screens changed" if changed else f"No iPhone screen changed ({compared} compared)"
    parts = [MARK, f"### {title}"]
    if changed:
        parts.append(pictures(changed[:SHOWN]))
    parts += folded("More changed screens", changed[SHOWN:])
    parts += folded("Tiny differences, often just the time of day", small)
    parts += folded("Differ from run to run, like progress and spinners", timed)
    before = f"Before is main, from {', '.join(used)}. " if used else ""
    parts.append(f"<sub>{before}[Every picture at full size]({artifact_url})</sub>")
    return "\n\n".join(parts) + "\n"


def report(before, shots, out, used, artifact_url):
    out.mkdir(parents=True, exist_ok=True)

    def look(name):
        old, new = before / f"{name}.png", shots / f"{name}.png"
        share, boxes = difference(points(old), points(new)) if old.exists() else (1.0, [])
        if share:
            side_by_side(Image.open(old) if old.exists() else None, Image.open(new), boxes, out / f"{name}.webp")
            print(f"{name}: {share:.3%} changed" if old.exists() else f"{name}: new")
        return share

    names = screens(shots)
    # Threads will do: Pillow lets go of Python while it works.
    with ThreadPoolExecutor() as pool:
        shares = dict(zip(names, pool.map(look, names)))
    # The biggest change first.
    different = sorted((name for name in names if shares[name]), key=lambda name: -shares[name])
    timed = [name for name in different if name in TIMED and (before / f"{name}.png").exists()]
    small = [name for name in different if shares[name] <= SMALL and name not in timed]
    changed = [name for name in different if name not in timed and name not in small]
    (out / "comment.md").write_text(comment(changed, small, timed, len(names), used, artifact_url))


def screens(shots):
    """The -real shots are left out: they repeat a drawn screen with the status bar on."""
    return sorted(path.stem for path in shots.glob("*.png") if not path.stem.endswith("-real"))


def main(shots, out):
    base = subprocess.run(["git", "rev-parse", "HEAD^1"], check=True, stdout=subprocess.PIPE, text=True).stdout.strip()
    run = f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{os.environ['GITHUB_RUN_ID']}#artifacts"
    with tempfile.TemporaryDirectory() as folder:
        used = find_before(screens(shots), base, Path(folder))
        report(Path(folder), shots, out, used, run)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
