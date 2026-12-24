import type { Explore } from "@/lib/api.generated"

/** The album a pick id names, from anywhere in your Explore: new releases, the hero, rows or shelves. */
export function findPick(
  explore: Pick<Explore, "hero" | "new_releases" | "rows" | "shelves">,
  id: string,
): { artist: string; album: string } | null {
  const all = [
    ...explore.new_releases,
    ...(explore.hero ? [explore.hero] : []),
    ...explore.rows.flatMap((row) => row.picks),
    ...explore.shelves.flatMap((shelf) => shelf.items),
  ]
  const found = all.find((item) => item.id === id)
  return found ? { artist: found.artist, album: found.album } : null
}

/** `/explore?pick=` takes only a pick id's shape, like `release:mb:<uuid>` or `deezer:302127`. */
export function pickParam(value: unknown): string | undefined {
  if (typeof value !== "string") return undefined
  const id = value.trim()
  return id && id.length <= 200 && /^[A-Za-z0-9:._-]+$/.test(id) ? id : undefined
}

/** An album as Explore suggested it: what it's similar to, and whether Not for me fits. */
export type ExploreSuggestion = {
  id: string
  artist: string
  album: string
  year: number | null
  /** Your albums that led here ("Similar to:"), most telling first. */
  because: string[]
  /** Not for me: a suggestion, not a new release and not one the library has (iOS AlbumView). */
  dismissible: boolean
}

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase()

/**
 * The album by name in your Explore: the hero and rows first (they say why), then shelves, then
 * new releases. Null when Explore doesn't have it, or the library does.
 */
export function suggestionFor(
  explore: Pick<Explore, "hero" | "new_releases" | "rows" | "shelves">,
  artist: string,
  album: string,
): ExploreSuggestion | null {
  const matches = (item: { artist: string; album: string }) => same(item.artist, artist) && same(item.album, album)
  const pick = [...(explore.hero ? [explore.hero] : []), ...explore.rows.flatMap((row) => row.picks)].find(matches)
  if (pick) return { id: pick.id, artist: pick.artist, album: pick.album, year: pick.year, because: pick.because, dismissible: true }
  const shelved = explore.shelves.flatMap((shelf) => shelf.items).find((item) => matches(item) && !item.library_album)
  if (shelved) {
    return { id: shelved.id, artist: shelved.artist, album: shelved.album, year: shelved.year, because: [], dismissible: true }
  }
  const release = explore.new_releases.find(matches)
  if (release) {
    return { id: release.id, artist: release.artist, album: release.album, year: release.year, because: [], dismissible: false }
  }
  return null
}
