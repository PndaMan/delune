import { describe, expect, test } from "bun:test"

import type { Candidate } from "@/lib/api"
import { type LibraryMatch, ownership } from "@/lib/library"

// A note word beside a version word hides nothing: "(Mono Remix)" isn't the plain song.
const folder = (names: string[]) =>
  ({
    id: "c",
    title: "Glass Hours",
    parent: "Velvet Harbor",
    files: names.map((name) => ({ name, path: name, audio: true })),
  }) as unknown as Candidate
const holding = (titles: string[]): LibraryMatch => ({
  state: "in-library",
  album: "Glass Hours",
  artist: "Velvet Harbor",
  year: 2011,
  tracks: titles.map((title, i) => ({ title, track: i + 1, disc: 1 })),
  quality_label: null,
  quality: null,
  navidrome_link: null,
})

describe("a note word hides no version", () => {
  const tags = [
    " (Clean Harbor Remix)",
    " (Live - Remastered 2011)",
    " (Mono Remix)",
    " (Explicit Remix)",
    " (Re-Recorded)",
    " (Intro)",
    " (8D Audio)",
    " II",
  ]
  test.each(tags)("%s", (tag) => {
    const name = `01 Glass Hours${tag}.flac`
    expect([...(ownership(folder([name]), holding(["Glass Hours"]))?.missing ?? [])]).toEqual([name])
  })
})
