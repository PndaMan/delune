import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import type { Candidate } from "@/lib/api.generated"
import { type LibraryMatch, ownership } from "@/lib/library"
import { isQuality } from "@/lib/track-name"
import * as main from "@/lib/track-name.main"

// The shared table every matcher agrees on: server (delune-server library.rs), web, iOS
// (LibraryCopyTests). Regenerate with `bun scripts/matching-fixtures.ts`.
type TrackCase = { id: string; library: string; file: string; owned: boolean; artist?: string; album?: string }
type FolderCase = { id: string; library: string[]; files: string[]; missing: string[] }
const table = JSON.parse(readFileSync(join(import.meta.dir, "../../../fixtures/matching/tracks.json"), "utf8")) as {
  artist: string
  album: string
  cases: TrackCase[]
  folders: FolderCase[]
}

const library = (titles: string[], at: { artist?: string; album?: string } = {}): LibraryMatch => ({
  state: "in-library",
  album: at.album ?? table.album,
  artist: at.artist ?? table.artist,
  year: null,
  tracks: titles.map((title, i) => ({ title, track: i + 1, disc: null, duration_secs: null })),
  quality_label: null,
  quality: null,
  navidrome_link: null,
})

const folder = (files: string[]) =>
  ({ files: files.map((name) => ({ name, audio: !name.endsWith(".jpg"), size: 1 })) }) as unknown as Candidate

describe("a shared file against a library song", () => {
  const audio = table.cases.filter((c) => !c.file.endsWith(".jpg"))
  test.each(audio.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const owned = ownership(folder([c.file]), library([c.library], c))
    expect({ file: c.file, owned: owned?.owned === 1 }).toEqual({ file: c.file, owned: c.owned })
  })
})

describe("a folder against a library album", () => {
  test.each(table.folders.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const owned = ownership(folder(c.files), library(c.library))
    expect([...(owned?.missing ?? [])].sort()).toEqual([...c.missing].sort())
  })
})


// --- The oracle: titles crossed with every decoration (fixtures/matching/oracle.json) -------

type Pair = [file: string, library: string, owned: 0 | 1 | 2, main: 0 | 1, reason: string]
const oracle = JSON.parse(readFileSync(join(import.meta.dir, "../../../fixtures/matching/oracle.json"), "utf8")) as {
  pairs: Pair[]
}

// main's ownership (ce6a1def): one library title, by main's own rules.
const ownedOnMain = (file: string, title: string) =>
  main.sameTitle(main.titleKey(main.parseTrackName(file).title), main.titleKey(title))
// The three oracle tests ask the same pairs: each is worked out once.
const owns = new Map<string, boolean>()
const ownedNow = (file: string, title: string) => {
  const key = `${file}\u0000${title}`
  let owned = owns.get(key)
  if (owned === undefined) {
    owned = ownership(folder([file]), library([title]))?.owned === 1
    owns.set(key, owned)
  }
  return owned
}

/**
 * Pairs main owned that this doesn't own, reviewed as main's mistakes. Nothing else main owned
 * may go missing.
 */
const MAINS_MISTAKES: Record<string, string> = {
  "longer-title": '"Night" owned "Nightmare" and "Rain" owned "Harbor Rain": a longer title is another song.',
  "shorter-title": '"Nightmare" owned "Night".',
  "part-number": '"Tide" owned "Tide Pt. 2".',
  "version-word-main-missed": '"(Reprise)" and "(Interlude)" are other recordings; main knew only some version words.',
  "other-recording": '"Glass Hours" owned "Glass Hours (MTV Unplugged)" and "(Sped Up)": other recordings.',
  "recording-word-title": '"Glass Hours (Live)" owned a song named "Live".',
  "other-song": "A title inside another song's name with a tag.",
  "unknown-bracket": '"(Reimagined)", "(Medley)" and made-up words in brackets are other recordings: only known tags drop out.',
  "version-tag": '"(Live 1977)", "(with Orchestra)" and "(Original Version)" are other recordings.',
  "take-or-skit": '"(Alternate Take)", "(Rehearsal)" and "(Skit)" are other recordings.',
  "title-tail": '"07 Glass Hours - Part 2" and "01 Love - Song": a tail after the title is part of it.',
  "note-hides-version": '"(Mono Remix)", "(Live - Remastered 2011)" and "(Intro)" are other recordings, a note word beside them or not.',
}

describe("the oracle", () => {
  test("is big and was judged by main as it is now", () => {
    expect(oracle.pairs.length).toBeGreaterThan(10_000)
    const stale = oracle.pairs.filter(([file, title, , was]) => ownedOnMain(file, title) !== (was === 1))
    expect(stale.slice(0, 5)).toEqual([])
  })

  test("nothing main owned goes missing, past main's reviewed mistakes", () => {
    const lost = oracle.pairs
      .filter(([file, title]) => ownedOnMain(file, title) && !ownedNow(file, title))
      .filter(([, , , , reason]) => !(reason in MAINS_MISTAKES))
      .map(([file, title]) => `${file} against ${title}`)
    expect(lost.slice(0, 30)).toEqual([])
    expect(lost.length).toBe(0)
  })

  test("a mark main didn't make is only a deliberate one", () => {
    // Deliberate: a pair built from the same title (1). Anything else this owns, main must have.
    const added = oracle.pairs
      .filter(([file, title, owned]) => owned !== 1 && ownedNow(file, title) && !ownedOnMain(file, title))
      .map(([file, title]) => `${file} against ${title}`)
    expect(added.slice(0, 30)).toEqual([])
    expect(added.length).toBe(0)
  })

  test("every pair is what a person means", () => {
    const wrong = oracle.pairs
      .filter(([file, title, owned]) => ownedNow(file, title) !== (owned === 1))
      .map(([file, title, owned]) => `${file} against ${title}: ${owned ? "owned" : "not owned"}`)
    expect(wrong.slice(0, 30)).toEqual([])
    expect(wrong.length).toBe(0)
  }, 30_000)
})

// The same lists as song_match.rs's `tags_that_say_how_a_file_was_made`.
test("tags that say how a file was made", () => {
  const tags = ["24-96", "24bit-96kHz", "24bit", "24 Bit", "16-44.1", "24-192 FLAC", "FLAC", "MP3 320", "320kbps"]
  tags.push("320 kbps", "HQ", "Hi-Res", "hi res", "Lossless", "WEB", "2011", "96kHz", "flac 24-96", "v0")
  for (const tag of tags) expect({ tag, quality: isQuality(tag) }).toEqual({ tag, quality: true })
  const not = ["", "Live", "01", "2", "Pt. 2", "24", "Glass Hours", "1999 Lanterns", "4-5", "24 bit remaster", "12345"]
  for (const tag of not) expect({ tag, quality: isQuality(tag) }).toEqual({ tag, quality: false })
})
