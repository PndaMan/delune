#!/usr/bin/env python3
"""The outside downloader the walks give delune (Settings > Other sources, command mode): instead of
fetching anything it writes the songs a catalogue link names, as quiet noise, into the folder delune gives.

Its copy is tagged the way another release of the album would be: a later year, and "The" before the album
artist. Songs that fill in a library album must join it anyway.

    fake_downloader.py <catalogue.json> <deezer link> <output folder>
"""

import json
import re
import sys
from pathlib import Path

import audio


def main():
    catalogue, link, output = sys.argv[1:4]
    albums = json.loads(Path(catalogue).read_text())["albums"]
    found = re.search(r"/(track|album)/(\d+)", link)
    if not found:
        sys.exit(f"Not a link I know: {link}")
    kind, wanted = found[1], int(found[2])
    for album in albums:
        for track in album["tracks"]:
            if wanted != (track["id"] if kind == "track" else album["id"]):
                continue
            tags = [
                ("TITLE", track["title"]), ("ARTIST", album["artist"]), ("ALBUMARTIST", album["artist"] if kind == "album" else f"The {album['artist']}"),
                ("ALBUM", album["title"]), ("DATE", str(album["year"] + 13)), ("TRACKNUMBER", str(track["position"])),
            ]
            name = f"{track['position']:02} - {track['title']}.flac"
            (Path(output) / name).write_bytes(audio.noise_flac(track["seconds"], tags, seed=track["id"]))
            print(f"Wrote {name}", flush=True)
            if kind == "track":
                return


if __name__ == "__main__":
    main()
