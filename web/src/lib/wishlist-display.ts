import { formatAgo } from "@/lib/format"
import type { WishlistItem } from "@/lib/wishlist"

/**
 * The album and artist to show for an item: as the server keeps them, else from its cover address
 * when the server wrote one, else split from "Artist - Album", else the query as it was typed.
 */
export function wishDisplay(
  item: Pick<WishlistItem, "query" | "cover"> & Partial<Pick<WishlistItem, "artist" | "album">>,
): { title: string; artist: string | null } {
  if (item.album?.trim()) return { title: item.album.trim(), artist: item.artist?.trim() || null }
  if (item.cover) {
    const params = new URL(item.cover, "http://x").searchParams
    const album = params.get("album")?.trim()
    const artist = params.get("artist")?.trim()
    if (album) return { title: album, artist: artist || null }
  }
  for (const dash of [" - ", " – ", " — "]) {
    const at = item.query.indexOf(dash)
    if (at > 0) {
      const artist = item.query.slice(0, at).trim()
      const title = item.query.slice(at + dash.length).trim()
      if (artist && title) return { title, artist }
    }
  }
  return { title: item.query, artist: null }
}

/** Where an item is, in a word or two. */
export function wishStatus(
  item: Pick<WishlistItem, "download_id" | "paused" | "last_searched" | "last_matches">,
  now = Date.now(),
): string {
  if (item.download_id) return "Downloading"
  if (item.paused) return "Paused"
  if (!item.last_searched) return "Looking soon"
  if (item.last_matches) return "No good copy yet"
  return `Looked ${formatAgo(item.last_searched, now)}`
}

/** Found first, then still looking, then paused; newest first within each. */
export function orderWishes(items: WishlistItem[]): WishlistItem[] {
  const rank = (item: WishlistItem) => (item.download_id ? 0 : item.paused ? 2 : 1)
  return [...items].sort((a, b) => rank(a) - rank(b) || b.added_at - a.added_at)
}
