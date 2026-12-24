// Run with `bun test`. Not part of the app's typecheck (see tsconfig.app.json).
import { describe, expect, test } from "bun:test"

import type { Pick as ExplorePick, Shelf } from "./api.generated"
import { findPick, pickParam, suggestionFor } from "./explore-links"

const pick = (id: string, artist: string, album: string): ExplorePick => ({
  id,
  artist,
  album,
  year: 2026,
  cover: null,
  deezer_album: null,
  because: [],
  tracks: null,
  duration_secs: null,
  state: null,
})

const explore = {
  hero: pick("deezer:1", "Burial", "Untrue"),
  new_releases: [pick("release:mb:0b5c", "Four Tet", "Three"), pick("release:302127", "Jai Paul", "Leak")],
  rows: [{ kind: "because" as const, seed: null, picks: [pick("deezer:2", "Bicep", "Isles")] }],
  shelves: [
    {
      id: "decade:1990",
      kind: "decade",
      title: "1990s",
      items: [{ id: "deezer:3", artist: "Massive Attack", album: "Mezzanine", year: 1998, cover: null }],
    } as unknown as Shelf,
  ],
}

describe("findPick", () => {
  test("finds a release in Out now, MusicBrainz-only ones too", () => {
    expect(findPick(explore, "release:mb:0b5c")).toEqual({ artist: "Four Tet", album: "Three" })
    expect(findPick(explore, "release:302127")).toEqual({ artist: "Jai Paul", album: "Leak" })
  })
  test("finds the hero, rows and shelves", () => {
    expect(findPick(explore, "deezer:1")?.album).toBe("Untrue")
    expect(findPick(explore, "deezer:2")?.album).toBe("Isles")
    expect(findPick(explore, "deezer:3")?.album).toBe("Mezzanine")
  })
  test("an unknown id finds nothing", () => {
    expect(findPick(explore, "deezer:999")).toBeNull()
    expect(findPick({ ...explore, hero: null }, "deezer:1")).toBeNull()
  })
})

describe("pickParam", () => {
  test("keeps pick ids", () => {
    expect(pickParam("release:mb:0b5c-11aa")).toBe("release:mb:0b5c-11aa")
    expect(pickParam(" deezer:302127 ")).toBe("deezer:302127")
  })
  test("drops anything else", () => {
    expect(pickParam(undefined)).toBeUndefined()
    expect(pickParam(42)).toBeUndefined()
    expect(pickParam("")).toBeUndefined()
    expect(pickParam("../admin")).toBeUndefined()
    expect(pickParam("a b")).toBeUndefined()
    expect(pickParam("x".repeat(201))).toBeUndefined()
  })
})

describe("suggestionFor", () => {
  test("a pick says what it's like and can be said no to", () => {
    const withWhy = { ...explore, hero: { ...pick("deezer:1", "Burial", "Untrue"), because: ["Kid A", "Mezzanine"] } }
    expect(suggestionFor(withWhy, "burial", "UNTRUE")).toMatchObject({ id: "deezer:1", because: ["Kid A", "Mezzanine"], dismissible: true })
  })

  test("a shelf album the library doesn't have can be said no to", () => {
    expect(suggestionFor(explore, "Massive Attack", "Mezzanine")).toMatchObject({ id: "deezer:3", dismissible: true })
  })

  test("an owned shelf album isn't a suggestion", () => {
    const owned = {
      ...explore,
      shelves: [{ ...explore.shelves[0], items: [{ ...explore.shelves[0].items[0], library_album: "nd-1" }] }],
    }
    expect(suggestionFor(owned, "Massive Attack", "Mezzanine")).toBeNull()
  })

  test("new releases have no Not for me", () => {
    expect(suggestionFor(explore, "Jai Paul", "Leak")).toMatchObject({ dismissible: false })
  })

  test("an album Explore doesn't have", () => {
    expect(suggestionFor(explore, "Nobody", "Nothing")).toBeNull()
  })
})
