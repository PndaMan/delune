import { describe, expect, test } from "bun:test"

import { orderWishes, wishDisplay, wishStatus } from "@/lib/wishlist-display"
import type { WishlistItem } from "@/lib/wishlist"

const item = (over: Partial<WishlistItem>): WishlistItem => ({
  id: "1",
  query: "Burial Untrue",
  track: null,
  playlist: null,
  added_by: "aidan",
  added_at: 100,
  auto_download: true,
  min_quality: "lossless",
  paused: false,
  last_searched: null,
  last_matches: 0,
  best: null,
  download_id: null,
  cover: null,
  artist: null,
  album: null,
  ...over,
})

describe("wishDisplay", () => {
  test("shows the album over its artist when the server keeps them apart", () => {
    expect(wishDisplay(item({ query: "Burial Untrue", artist: "Burial", album: "Untrue" }))).toEqual({
      title: "Untrue",
      artist: "Burial",
    })
  })
  test("reads album and artist from the cover address", () => {
    expect(wishDisplay(item({ cover: "/api/v1/artwork/image?artist=Burial&album=Untrue+%282007%29" }))).toEqual({
      title: "Untrue (2007)",
      artist: "Burial",
    })
  })
  test("splits Artist - Album", () => {
    expect(wishDisplay(item({ query: "Burial – Untrue" }))).toEqual({ title: "Untrue", artist: "Burial" })
  })
  test("falls back to the query", () => {
    expect(wishDisplay(item({ cover: "/api/v1/artwork/image?q=Burial+Untrue" }))).toEqual({
      title: "Burial Untrue",
      artist: null,
    })
  })
})

describe("wishStatus", () => {
  test("is a word or two", () => {
    expect(wishStatus(item({ download_id: "d" }))).toBe("Downloading")
    expect(wishStatus(item({ paused: true }))).toBe("Paused")
    expect(wishStatus(item({}))).toBe("Looking soon")
    expect(wishStatus(item({ last_searched: 1, last_matches: 3 }))).toBe("No good copy yet")
    expect(wishStatus(item({ last_searched: 1_000 }), 1_000_000 + 5 * 60_000)).toBe("Looked 5 min ago")
  })
})

test("orderWishes puts found first and paused last", () => {
  const list = [
    item({ id: "p", paused: true, added_at: 9 }),
    item({ id: "w1", added_at: 1 }),
    item({ id: "d", download_id: "x", added_at: 0 }),
    item({ id: "w2", added_at: 5 }),
  ]
  expect(orderWishes(list).map((w) => w.id)).toEqual(["d", "w2", "w1", "p"])
})
