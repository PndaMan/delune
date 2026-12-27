import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import type { Candidate } from "@/lib/api.generated"
import { type LibraryMatch, ownership } from "@/lib/library"

// The shared table every matcher agrees on: server (delune-server library.rs), web, iOS
// (LibraryCopyTests). Regenerate with `bun scripts/matching-fixtures.ts`.
type TrackCase = { id: string; library: string; file: string; owned: boolean }
type FolderCase = { id: string; library: string[]; files: string[]; missing: string[] }
const table = JSON.parse(readFileSync(join(import.meta.dir, "../../../fixtures/matching/tracks.json"), "utf8")) as {
  artist: string
  album: string
  cases: TrackCase[]
  folders: FolderCase[]
}

const library = (titles: string[]): LibraryMatch => ({
  state: "in-library",
  album: table.album,
  artist: table.artist,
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
    const owned = ownership(folder([c.file]), library([c.library]))
    expect({ file: c.file, owned: owned?.owned === 1 }).toEqual({ file: c.file, owned: c.owned })
  })
})

describe("a folder against a library album", () => {
  test.each(table.folders.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const owned = ownership(folder(c.files), library(c.library))
    expect([...(owned?.missing ?? [])].sort()).toEqual([...c.missing].sort())
  })
})
