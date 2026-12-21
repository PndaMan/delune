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
