/**
 * What each topic on `/api/v1/events` refreshes. Kept apart from the hook so the
 * map can be tested on its own (`bun test`).
 *
 * Every key here is a prefix: `["library"]` refreshes `["library", "stats"]` too.
 */
import type { QueryClient } from "@tanstack/react-query"

export type KeyPrefix = readonly string[]

const MAP: Record<string, readonly KeyPrefix[]> = {
  // Progress moves numbers in the download list, and a saved playlist's missing albums.
  progress: [["downloads"], ["playlists"]],
  // A download changing state moves what Review, the library, requests, hunts and playlists show.
  downloads: [["downloads"], ["library"], ["requests"], ["hunts"], ["playlists"]],
  requests: [["requests"]],
  notifications: [["notifications"]],
  wishlist: [["wishlist"]],
  follows: [["follows"]],
  sharing: [["sharing"]],
  people: [["people"]],
  naming: [["naming"], ["naming-preview"], ["naming-tokens"]],
  // Who you are and what you may do; signing a device out shows on the device list.
  session: [["session"], ["devices"]],
  soulseek: [["soulseek"]],
  chat: [["chat"]],
  // A favourite's fresh share list replaces the saved copy on screen.
  favourites: [["favourites"], ["share-tree"]],
  bandcamp: [["bandcamp"]],
  soundcloud: [["soundcloud"]],
  automation: [["automation"]],
  "import-options": [["import-options"]],
  external: [["external"]],
  // An integration connected, checked or moved: the list, and Get best copy's "Fetch with".
  integrations: [["integrations"], ["sources"], ["session"]],
  // A hunt moving on changes what a saved playlist says about the album.
  hunts: [["hunts"], ["playlists"]],
  playlists: [["playlists"]],
  explore: [["explore"]],
  diary: [["diary"]],
  // Server addresses, and the trash's days the library check shows.
  settings: [["settings"], ["library", "health"]],
  // A library check finished in the background.
  library: [["library", "health"], ["library", "tags"], ["library", "splits"]],
}

/** The queries to refresh for `topic`, or "all" when the server says it lost track. */
export function keysFor(topic: string): readonly KeyPrefix[] | "all" {
  if (topic === "all") return "all"
  // A topic this page doesn't know yet still refreshes whatever goes by its name.
  return MAP[topic] ?? [[topic]]
}

/** Refresh what `topic` names. Only queries on screen refetch; the rest go stale. */
export function applyTopic(client: QueryClient, topic: string): void {
  const keys = keysFor(topic)
  if (keys === "all") {
    void client.invalidateQueries()
    return
  }
  for (const queryKey of keys) void client.invalidateQueries({ queryKey: [...queryKey] })
}

/** Every topic the map knows, for tests. */
export const KNOWN_TOPICS = Object.keys(MAP)

/** Wait before reconnecting after `attempt` failures in a row: 1 s doubling to 30 s. */
export function reconnectDelay(attempt: number): number {
  return Math.min(30_000, 1_000 * 2 ** Math.max(0, attempt))
}

/** Poll every `ms` only while the events stream is down; while it's up, events do it. */
export function fallback(live: boolean, ms: number): number | false {
  return live ? false : ms
}
