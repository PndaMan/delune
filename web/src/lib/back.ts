import { useRouter, useRouterState } from "@tanstack/react-router"
import { useCallback, useEffect, useSyncExternalStore } from "react"

// Back, the iOS way: a pushed page's back button names the page it came from and
// returns to it as it was (browser history, so scroll and filters come back too).
// Opened straight from a link, it goes up to its section instead.

/** What a page is called in a back button, from its path. */
export function pageLabel(pathname: string, search: Record<string, unknown> = {}): string {
  const segments = pathname.split("/").filter(Boolean).map(decode)
  const [first, second, third] = segments
  switch (first) {
    case undefined:
      return "Search"
    case "artist":
      return second ?? "Artist"
    case "album":
    case "song":
      return third ?? "Search"
    case "downloads":
      return "Downloads"
    case "review":
      return "Review"
    case "radar":
      return "New releases"
    case "stats":
      // The row that opens it says "Your library", so its back does too.
      return "Your library"
    case "history":
      return "History"
    case "playlists":
      return "Playlists"
    case "diary":
      return "Diary"
    case "soulseek":
      // A person, a conversation or a room is named by who or what it is.
      return (second === "users" || second === "messages" || second === "rooms") && third ? third : "Soulseek"
    case "settings":
      return (second && SETTINGS[second]) || "Settings"
    case "shelf":
      return typeof search.title === "string" ? search.title : "Search"
    default:
      return "Back"
  }
}

/** Settings sections by their path, named as their row in Settings names them. */
const SETTINGS: Record<string, string> = {
  account: "Account",
  notifications: "Notifications",
  appearance: "Appearance",
  bandcamp: "Bandcamp",
  unplayed: "Never played",
  sharing: "Sharing",
  transfers: "Downloads",
  library: "Library and imports",
  tidy: "Library and imports",
  automation: "Automation",
  people: "People",
  server: "Server",
  connections: "Connections",
  sources: "Other sources",
  services: "Services",
  health: "Health",
}

function decode(segment: string) {
  try {
    return decodeURIComponent(segment)
  } catch {
    return segment
  }
}

type Location = { pathname: string; search: string; state: { key?: string; __TSR_key?: string } }

const KEY = "delune.back"
const cameFrom = new Map<string, string>(read())
const listeners = new Set<() => void>()

function read(): [string, string][] {
  try {
    const saved = sessionStorage.getItem(KEY)
    return saved ? (JSON.parse(saved) as [string, string][]) : []
  } catch {
    return []
  }
}

function keyOf(location: Location): string | null {
  return location.state.__TSR_key ?? location.state.key ?? null
}

function labelOf(location: Location) {
  return pageLabel(location.pathname, Object.fromEntries(new URLSearchParams(location.search)))
}

/**
 * Remember, for each history entry a push lands on, the page it was opened from.
 * Replacing an entry (a redirect) keeps what the replaced one came from.
 */
export function noteNavigation(from: Location, to: Location, action: string) {
  const toKey = keyOf(to)
  const fromKey = keyOf(from)
  if (!toKey || toKey === fromKey || cameFrom.has(toKey)) return
  const label =
    action === "PUSH"
      ? ((fromKey && named.get(fromKey)) ?? labelOf(from))
      : action === "REPLACE" && fromKey
        ? cameFrom.get(fromKey)
        : undefined
  if (!label) return
  cameFrom.set(toKey, label)
  // A tab's worth is plenty; the oldest go first.
  while (cameFrom.size > 200) cameFrom.delete(cameFrom.keys().next().value as string)
  try {
    sessionStorage.setItem(KEY, JSON.stringify([...cameFrom]))
  } catch {
    // Private mode: back still works for this visit.
  }
  for (const listener of listeners) listener()
}

/** Follow the router's history so every pushed page knows where it came from. */
export function trackBack(history: {
  location: Location
  subscribe: (cb: (args: { location: Location; action: { type: string } }) => void) => () => void
}) {
  let last = history.location
  return history.subscribe(({ location, action }) => {
    noteNavigation(last, location, action.type)
    last = location
  })
}

/** Titles pages gave themselves, by history entry, when their path doesn't say (a playlist's). */
const named = new Map<string, string>()

/** Name this page in the next page's back button: its title, not its section. */
export function nameForBack(location: Location, title: string) {
  const key = keyOf(location)
  if (!key || !title) return
  named.set(key, title)
  while (named.size > 200) named.delete(named.keys().next().value as string)
}

/** `nameForBack` for the page on screen. */
export function useNameForBack(title: string | undefined) {
  const location = useRouterState({ select: (state) => state.location })
  useEffect(() => {
    if (title) nameForBack(location as unknown as Location, title)
  }, [location, title])
}

/** Only for tests. */
export function forgetNavigation() {
  cameFrom.clear()
  named.clear()
}

export function cameFromLabel(location: Location): string | null {
  const key = keyOf(location)
  return key ? (cameFrom.get(key) ?? null) : null
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/**
 * The back button for a pushed page: where it goes and what it says. `parent` is
 * where the page sits when it was opened straight from a link.
 */
export function useBack(parent: { to: string; label: string; search?: Record<string, unknown> }) {
  const router = useRouter()
  const location = useRouterState({ select: (state) => state.location })
  const previous = useSyncExternalStore(subscribe, () => cameFromLabel(location as unknown as Location))
  const go = useCallback(() => {
    if (previous) router.history.back()
    else void router.navigate({ to: parent.to, search: parent.search ?? {} } as never)
  }, [previous, router, parent.to, parent.search])
  return { label: previous ?? parent.label, go }
}
