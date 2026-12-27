import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import type { Candidate } from "@/lib/api.generated"
import { type LibraryMatch, ownership } from "@/lib/library"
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

// main's ownership (ce6a1def): any library title matches, by main's own rules.
function ownedOnMain(file: string, titles: string[]): boolean {
  const key = main.titleKey(main.parseTrackName(file).title)
  return titles.some((t) => main.sameTitle(key, main.titleKey(t)))
}

describe("nothing main owned goes missing", () => {
  // Owned on main, missing now: allowed only where the table says main was wrong ("Night" owned
  // "Nightmare").
  test("over the whole file table", () => {
    const lost = table.cases
      .filter((c) => !c.file.endsWith(".jpg") && ownedOnMain(c.file, [c.library]))
      .filter((c) => ownership(folder([c.file]), library([c.library], c))?.owned !== 1)
      .filter((c) => c.owned)
      .map((c) => c.id)
    expect(lost).toEqual([])
  })
  test("main's false marks are the table's", () => {
    const wrong = table.cases.filter((c) => !c.file.endsWith(".jpg") && ownedOnMain(c.file, [c.library]) && !c.owned)
    expect(wrong.length).toBeGreaterThan(0)
    expect(wrong.some((c) => c.id === "prefix-word-1")).toBe(true)
  })
})
