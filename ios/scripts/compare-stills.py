#!/usr/bin/env python3
"""How far stills are from the simulator's display: compare-stills.py <folder>

For every <name>-real.png, shrinks it and <name>.png to 100 × 218 cells and prints the share that differ,
with where. A lot means something didn't draw, or drew in the wrong place. The status bar is left out:
stills never have one. Uses sips, so macOS only.
"""
import subprocess
import sys
import tempfile
from pathlib import Path

WIDTH, HEIGHT, STATUS_BAR = 100, 218, 17
# Per mille of the cells. Spinners and progress differ by about 20; the keyboard is a quarter of the screen.
WARN = 50
KEYBOARD = {"diary-note"}


def cells(png, work):
    bmp = Path(work) / f"{png.stem}.bmp"
    subprocess.run(["sips", "-s", "format", "bmp", "-z", str(HEIGHT), str(WIDTH), str(png), "--out", str(bmp)],
                   check=True, stdout=subprocess.DEVNULL)
    data = bmp.read_bytes()
    start, width, height = (int.from_bytes(data[at:at + 4], "little", signed=True) for at in (10, 18, 22))
    size = int.from_bytes(data[28:30], "little") // 8
    stride = (width * size + 3) // 4 * 4
    rows = [[data[start + y * stride + x * size:][:3] for x in range(width)] for y in range(abs(height))]
    return rows if height < 0 else rows[::-1]


def main(folder):
    with tempfile.TemporaryDirectory() as work:
        for real in sorted(folder.glob("*-real.png")):
            name = real.stem.removesuffix("-real")
            still = folder / f"{name}.png"
            if not still.exists():
                print(f"::warning::{name} has a real shot but no still")
                continue
            a, b = cells(still, work), cells(real, work)
            off = [sum(any(abs(p - q) > 16 for p, q in zip(x, y)) for x, y in zip(a[row], b[row]))
                   for row in range(STATUS_BAR, HEIGHT)]
            share = sum(off) * 1000 // (WIDTH * len(off))
            rows = [row for row, count in enumerate(off, STATUS_BAR) if count > 2]
            where = f", between {rows[0] * 100 // HEIGHT}% and {rows[-1] * 100 // HEIGHT}% of the way down" if rows else ""
            print(f"{name}: {share}‰ differs{where}")
            if share > WARN and name not in KEYBOARD:
                print(f"::warning::{name}.png is {share}‰ off its real shot")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]))
