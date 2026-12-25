"""Makes a heavy user's music library out of nothing: invented names, silent files, and the problems the
Library pages look for. The same size always gives the same library.

    python3 library.py <music folder> <catalogue.json> [--albums 1500] [--songs 18000]

`catalogue.json` is what the stub music service (catalogue.py) knows: every album here with its whole
tracklist, and a few the library doesn't have.
"""

import argparse
import json
import random
import shutil
import sys
import time
from pathlib import Path

import audio

FIRST = """Amber Birch Cobalt Dapple Ember Fallow Gorse Hollow Indigo Juniper Kestrel Linden Marrow Nettle Ochre
Pewter Quarry Russet Saffron Thistle Umber Vesper Willow Yarrow Zephyr Alder Bracken Cinder Drift Elder""".split()
SECOND = """Arcade Bureau Cartel Division Engine Foundry Garden Harbour Institute Junction Kiosk Library Motel
Notebook Orchard Parade Quartet Railway Society Theatre Union Vault Workshop Yard Almanac Brigade Choir Depot""".split()
PEOPLE = """Ansel Brisa Corwen Delphy Edrik Fenna Gavril Hesper Ilsa Jorun Kaspar Liesl Mirelle Nadir Orla Perrin
Quill Rosalba Sorrel Tamsin Ulrik Vianne Wystan Xanthe Yorick Zelda""".split()
FAMILY = """Ashgrove Brackwell Copperfen Dunmarsh Eversleigh Farrowdale Greywater Hollins Inkpen Jessamy Kettlewell
Larkhollow Merrowby Northgate Oakhanger Pennyfeather Quillan Ravensby Silverlode Tanglewood Underhay Vanterpool""".split()
WORDS = """paper lantern tide copper static winter orbit gravel velvet signal harbour ember mirror cedar neon hollow
river glass northern quiet second yellow borrowed distant lower seven salt wired hidden slow morning concrete""".split()
THINGS = """rooms letters engines hours maps windows birds stations gardens weather bridges echoes ladders stories
miles colours shadows fires houses signals roads islands machines numbers voices wires doors clouds tides cities""".split()
GENRES = ["Rock", "Electronic", "Jazz", "Folk", "Ambient", "Hip-Hop", "Classical", "Soul"]
EDITIONS = ["Deluxe Edition", "2011 Remaster", "20th Anniversary Edition", "Expanded Edition"]

# The albums the walks open by name.
FILL = "Harbour Lights Revisited"
FILL_ARTIST = "Marrowby Lanterns"
FILL_HAVE = 6
SONG = "Unsent Postcards"
SONG_ARTIST = "Nadir Inkpen"
FETCH = "Glass Meridian"
FETCH_ARTIST = "Orla Vanterpool"
# Six of nine songs, and an album that's whole although the catalogue sells it with bonus songs too.
GAPS = "Tin Roof Weather"
GAPS_ARTIST = "Pell Ottoway"
WHOLE = "Kitchen Radio"


def title(rng, n):
    words = rng.sample(WORDS, 2) + [rng.choice(THINGS)]
    return " ".join(words[-n:]).title()


class Maker:
    def __init__(self, root, seed=7):
        self.root = Path(root)
        self.rng = random.Random(seed)
        self.albums = []  # the catalogue
        self.songs = 0
        self.dirs = 0
        self.untagged = 0  # albums whose tags or cover the catalogue can put right
        self.covers = {
            size: [audio.png(size, tuple(self.rng.randrange(40, 200) for _ in range(3))) for _ in range(24)]
            for size in (600, 200)
        }

    def listing(self, artist, album, tracks, year, seconds=None):
        """An album as the catalogue lists it."""
        entry = {
            "id": 1000 + len(self.albums),
            "title": album,
            "artist": artist,
            "year": year,
            "tracks": [
                {"id": 1_000_000 + len(self.albums) * 100 + n, "title": t, "position": n + 1,
                 "seconds": seconds or self.rng.randrange(120, 330)}
                for n, t in enumerate(tracks)
            ],
        }
        self.albums.append(entry)
        return entry

    def write(self, entry, folder=None, only=None, kind="flac", cover=600, **changes):
        """The album's files in the library. `only` keeps some track positions, `changes` override tags."""
        artist, album, year = entry["artist"], entry["title"], entry["year"]
        path = self.root / (folder or f"{artist}/{year} - {album}")
        path.mkdir(parents=True, exist_ok=True)
        self.dirs += 1
        for track in entry["tracks"]:
            n = track["position"]
            if only and n not in only:
                continue
            tags = {
                "TITLE": track["title"], "ARTIST": artist, "ALBUMARTIST": artist, "ALBUM": album, "DATE": str(year),
                "TRACKNUMBER": str(n), "GENRE": GENRES[entry["id"] % len(GENRES)],
            }
            for key, value in changes.items():
                tags[key] = value(n) if callable(value) else value
            format = kind(n) if callable(kind) else kind
            pairs = list(tags.items())
            if format == "flac":
                data = audio.silent_flac(track["seconds"], pairs)
            elif format == "hires":
                data = audio.silent_flac(track["seconds"], pairs, 96000, 24)
            else:
                data = audio.silent_mp3(track["seconds"], pairs, int(format))
            name = f"{n:02} - {track['title']}.{'flac' if format in ('flac', 'hires') else 'mp3'}"
            (path / name).write_bytes(data)
            self.songs += 1
        if cover:
            (path / "cover.png").write_bytes(self.rng.choice(self.covers[cover]))


def build(root, albums, songs):
    m = Maker(root)
    rng = m.rng

    # First, the ones the walks open by name, in every size of library.
    wanted = ["Lantern Row", "Slate and Salt", "The Long Quay", "Ferry Weather", "Copper Tide", "Northern Moorings",
              "Signal Buoy", "Last Boat Out", "Harbour Lights"]
    m.write(m.listing(FILL_ARTIST, FILL, wanted, 1998, seconds=20), only=range(1, FILL_HAVE + 1))
    m.write(m.listing(SONG_ARTIST, SONG, ["Return to Sender", "Second Class", "Stamp Duty", "Wish You Weren't"], 2009,
                      seconds=20), only=[1, 2, 3])
    m.listing(FETCH_ARTIST, FETCH, ["Meridian", "Prism Weather", "Clear Until Noon", "Refraction"], 2021, seconds=20)
    m.write(m.listing(GAPS_ARTIST, GAPS, ["First Drops", "Gutter Song", "Umbrella Stand", "Low Pressure", "Tin Roof",
                                          "Puddle Light", "Weathervane", "Barometer", "After the Rain"], 2004,
                      seconds=20), only=[1, 2, 3, 5, 7, 9])
    plain = ["Kettle On", "Static and Toast", "Morning Show", "Traffic Report", "Dishes", "Sign Off"]
    m.write(m.listing(GAPS_ARTIST, WHOLE, plain, 2008, seconds=20))
    m.listing(GAPS_ARTIST, WHOLE, [*plain, "Dishes (Live)", "Sign Off (Demo)"], 2008, seconds=20)
    m.listing(GAPS_ARTIST, f"{WHOLE} (Deluxe Edition)", [*plain, "Dishes (Live)", "Sign Off (Demo)", "Late Show"], 2018,
              seconds=20)
    if not albums:
        return m
    artists = [f"{a} {b}" for a in FIRST for b in SECOND] + [f"{a} {b}" for a in PEOPLE for b in FAMILY]
    rng.shuffle(artists)
    # Like a real library: most artists have a few albums, a few have many.
    artists = artists[: max(4, albums // 4)]
    names = set()
    left = albums - m.dirs
    for i in range(left):
        while True:
            artist = artists[min(int(rng.expovariate(4) * len(artists)), len(artists) - 1)]
            name = title(rng, rng.choice([1, 2, 2, 3]))
            if (artist, name) not in names:
                break
        names.add((artist, name))
        if i % 25 == 3:
            name = f"{name} ({rng.choice(EDITIONS)})"
        # What's left, spread over the albums still to come.
        average = max(1, (songs - m.songs) / (left - i))
        count = max(1, min(60, round(rng.gauss(average, average / 4))))
        tracks, seen = [], set()
        while len(tracks) < count:
            t = title(rng, rng.choice([1, 2, 3, 3]))
            if t in seen:
                t = f"{t} {len(tracks) + 1}"
            seen.add(t)
            tracks.append(t)
        entry = m.listing(artist, name, tracks, rng.randrange(1965, 2026))
        kind = rng.choices(["flac", "hires", "320", "128"], [60, 10, 22, 8])[0]
        options = {"kind": kind}
        # Problems, a few percent of each, as a library that grew over years has.
        problem = i % 100
        m.untagged += 12 <= problem < 21
        if problem < 4 and count > 3:
            missing = set(rng.sample(range(1, count + 1), rng.randrange(1, max(2, count // 3))))
            options["only"] = [n for n in range(1, count + 1) if n not in missing]
        elif problem < 7:
            # The whole album again in another folder, not as good.
            m.write(entry, kind="flac")
            options |= {"kind": "128", "folder": f"{artist}/{entry['title']}"}
        elif problem < 10:
            options["kind"] = lambda n: "flac" if n % 3 else "128"
        elif problem == 10:
            options["DATE"] = lambda n: str(entry["year"]) if n % 2 else str(entry["year"] + 1)
        elif problem == 11:
            options["ALBUMARTIST"] = lambda n: artist if n % 3 else f"The {artist}"
        elif problem == 12:
            options["DATE"] = None
        elif problem == 13:
            options |= {"ALBUMARTIST": None, "ARTIST": lambda n: artist if n % 2 else f"{artist} feat. {artists[0]}"}
        elif problem == 14:
            options["TITLE"] = lambda n: f"Track {n}"
        elif problem < 18:
            options["cover"] = None
        elif problem < 21:
            options["cover"] = 200
        m.write(entry, **options)
    return m


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("music")
    parser.add_argument("catalogue")
    parser.add_argument("--albums", type=int, default=1500)
    parser.add_argument("--songs", type=int, default=18000)
    args = parser.parse_args()
    started = time.time()
    root = Path(args.music)
    if root.exists():
        shutil.rmtree(root)
    root.mkdir(parents=True)
    m = build(root, args.albums, args.songs)
    Path(args.catalogue).write_text(json.dumps({"albums": m.albums, "untagged": m.untagged}))
    print(f"{m.dirs} album folders, {m.songs} songs in {time.time() - started:.1f} s", file=sys.stderr)


if __name__ == "__main__":
    main()
