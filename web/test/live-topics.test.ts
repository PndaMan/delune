import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { QueryClient } from "@tanstack/react-query"

import { applyTopic, fallback, keysFor, KNOWN_TOPICS, reconnectDelay } from "../src/lib/live-topics"

/** The topic names the server sends, read from its source so the two can't drift. */
function serverTopics(): string[] {
  const source = readFileSync(new URL("../../crates/delune-server/src/events.rs", import.meta.url), "utf8")
  const names = [...source.matchAll(/Self::\w+ => "([a-z-]+)"/g)].map((m) => m[1])
  expect(names.length).toBeGreaterThan(10)
  return names
}

/** Which of `keys` are stale after the server says `topic`. */
function staleAfter(topic: string, keys: string[][]): string[] {
  const client = new QueryClient()
  for (const key of keys) client.setQueryData(key, 1)
  applyTopic(client, topic)
  return keys.filter((key) => client.getQueryState(key)?.isInvalidated).map((key) => key.join("/"))
}

describe("events to queries", () => {
  test("every topic the server sends refreshes something on purpose", () => {
    for (const topic of serverTopics()) expect(KNOWN_TOPICS).toContain(topic)
  })

  test("progress only touches the download list and saved playlists", () => {
    expect(
      staleAfter("progress", [["downloads"], ["library", "stats"], ["hunts"], ["requests"], ["playlists", "p1"]]),
    ).toEqual(["downloads", "playlists/p1"])
  })

  test("a download changing state moves Review, the library, requests, hunts and playlists", () => {
    const keys = [["downloads"], ["library", "stats"], ["library", "recent"], ["requests"], ["hunts"], ["wishlist"], ["playlists"]]
    expect(staleAfter("downloads", keys)).toEqual([
      "downloads",
      "library/stats",
      "library/recent",
      "requests",
      "hunts",
      "playlists",
    ])
  })

  test("saved playlists refresh on their own topic and when a hunt moves", () => {
    const keys = [["playlists"], ["playlists", "p1"], ["hunts"], ["downloads"]]
    expect(staleAfter("playlists", keys)).toEqual(["playlists", "playlists/p1"])
    expect(staleAfter("hunts", keys)).toEqual(["playlists", "playlists/p1", "hunts"])
  })

  test("each screen's own topic refreshes it, and nothing else", () => {
    const keys = [
      ["notifications"],
      ["hunts"],
      ["wishlist"],
      ["requests"],
      ["soulseek"],
      ["soulseek-stats"],
      ["chat"],
      ["chat", "user", "ann"],
      ["chat", "room", "jazz"],
      ["session"],
      ["devices"],
      ["people"],
    ]
    expect(staleAfter("notifications", keys)).toEqual(["notifications"])
    expect(staleAfter("hunts", keys)).toEqual(["hunts"])
    expect(staleAfter("playlists", keys)).toEqual([])
    expect(staleAfter("wishlist", keys)).toEqual(["wishlist"])
    expect(staleAfter("requests", keys)).toEqual(["requests"])
    expect(staleAfter("soulseek", keys)).toEqual(["soulseek"])
    expect(staleAfter("chat", keys)).toEqual(["chat", "chat/user/ann", "chat/room/jazz"])
    expect(staleAfter("session", keys)).toEqual(["session", "devices"])
    expect(staleAfter("people", keys)).toEqual(["people"])
  })

  test("a favourite's new share list replaces the saved one on screen", () => {
    expect(staleAfter("favourites", [["favourites"], ["share-tree", "bob"], ["soulseek-user", "bob"]])).toEqual([
      "favourites",
      "share-tree/bob",
    ])
  })

  test("naming refreshes the preview and tokens too", () => {
    expect(staleAfter("naming", [["naming"], ["naming-preview", "x"], ["naming-tokens"], ["import-options"]])).toEqual([
      "naming",
      "naming-preview/x",
      "naming-tokens",
    ])
  })

  test("after a gap the server asks for everything", () => {
    expect(keysFor("all")).toBe("all")
    expect(staleAfter("all", [["downloads"], ["chat"], ["session"]])).toEqual(["downloads", "chat", "session"])
  })

  test("a topic this page doesn't know yet refreshes its namesake", () => {
    expect(staleAfter("radio", [["radio", "now"], ["downloads"]])).toEqual(["radio/now"])
  })

  test("a finished library check refreshes the checks, not the rest of the library", () => {
    expect(
      staleAfter("library", [["library", "health"], ["library", "tags"], ["library", "splits"], ["library", "stats"]]),
    ).toEqual(["library/health", "library/tags", "library/splits"])
  })
})

describe("reconnecting", () => {
  test("backs off from a second to half a minute", () => {
    expect([0, 1, 2, 3, 4, 5, 6, 20].map(reconnectDelay)).toEqual([
      1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000, 30_000,
    ])
  })

  test("polls only while the stream is down", () => {
    expect(fallback(true, 5_000)).toBe(false)
    expect(fallback(false, 5_000)).toBe(5_000)
  })
})
