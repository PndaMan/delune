import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import type { Candidate, ResolvedLink } from "@/lib/api"
import { MAINS_MISTAKES } from "@/lib/mains-mistakes"
import * as main from "@/lib/track-name.main"
import { matchLink } from "@/lib/tracklist"

// A pasted link against a shared folder, by the shared fixtures (fixtures/matching): the same
// match ownership uses, knowing the link's artist and album.
type TrackCase = { id: string; library: string; file: string; owned: boolean; artist?: string; album?: string }
type FolderCase = { id: string; library: string[]; files: string[]; missing: string[] }
type Pair = [file: string, library: string, owned: 0 | 1, main: 0 | 1, reason: string]
const read = (name: string) => JSON.parse(readFileSync(join(import.meta.dir, `../../../fixtures/matching/${name}`), "utf8"))
const table = read("tracks.json") as { artist: string; album: string; cases: TrackCase[]; folders: FolderCase[] }
const oracle = read("oracle.json") as { artist: string; album: string; pairs: Pair[] }

const folder = (files: string[]) =>
  ({ files: files.map((name) => ({ name, audio: !name.endsWith(".jpg"), size: 1 })) }) as unknown as Candidate
const link = (kind: "album" | "track", titles: string[], artist: string, album: string) =>
  ({
    kind,
    title: kind === "album" ? album : titles[0],
    artist,
    album,
    tracks: kind === "album" ? titles.map((title) => ({ title, artist, album, duration_secs: null })) : [],
  }) as unknown as ResolvedLink
const albumHas = (files: string[], titles: string[], artist: string, album: string) => {
  const m = matchLink(folder(files), link("album", titles, artist, album))
  return m?.kind === "album" ? m.matched : -1
}
const trackHas = (file: string, title: string, artist: string, album: string) => {
  const m = matchLink(folder([file]), link("track", [title], artist, album))
  return m?.kind === "track" && !!m.file
}

describe("a linked song against a shared file", () => {
  const audio = table.cases.filter((c) => !c.file.endsWith(".jpg"))
  test.each(audio.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const [artist, album] = [c.artist ?? table.artist, c.album ?? table.album]
    expect({ file: c.file, album: albumHas([c.file], [c.library], artist, album) === 1, track: trackHas(c.file, c.library, artist, album) })
      .toEqual({ file: c.file, album: c.owned, track: c.owned })
  })
})

describe("a linked album against a shared folder", () => {
  test.each(table.folders.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const held = c.files.filter((f) => !f.endsWith(".jpg")).length - c.missing.length
    expect(albumHas(c.files, c.library, table.artist, table.album)).toBe(held)
  })

  test("a folder named Artist - Title is the whole album", () => {
    const titles = ["Glass Hours", "Sundial", "Northern Static", "Copper Weather", "Little Ash"]
    for (const shape of [(t: string, i: number) => `0${i + 1} - Velvet Harbor - ${t}.flac`, (t: string, i: number) => `0${i + 1}-velvet_harbor-${t.toLowerCase().replace(/ /g, "_")}.flac`]) {
      expect(albumHas(titles.map(shape), titles, "Velvet Harbor", "Paper Ships")).toBe(5)
    }
  })
})

describe("the oracle, as a linked album", () => {
  test("every pair is what a person means, and nothing main matched goes missing past its reviewed mistakes", () => {
    const now = oracle.pairs.map(([file, title]) => albumHas([file], [title], oracle.artist, oracle.album) === 1)
    const wrong = oracle.pairs.filter(([, , owned], i) => now[i] !== (owned === 1)).map(([f, t]) => `${f} against ${t}`)
    // main's matchLink: the file's title, read without context, by main's key.
    const lost = oracle.pairs
      .filter(([file, title, , , reason], i) => {
        const onMain = main.sameTitle(main.titleKey(main.parseTrackName(file).title), main.titleKey(title))
        return onMain && !now[i] && !(reason in MAINS_MISTAKES)
      })
      .map(([f, t]) => `${f} against ${t}`)
    expect(wrong.slice(0, 30)).toEqual([])
    expect(lost.slice(0, 30)).toEqual([])
    expect(wrong.length + lost.length).toBe(0)
  }, 60_000)
})
