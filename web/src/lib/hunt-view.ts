import { useMemo } from "react"

import type { Hunt } from "@/lib/api.generated"
import { useHunts } from "@/lib/hunts"
import { useStarts, withStarts } from "@/lib/optimistic"

/**
 * Hunts as the screen should show them: the server's, with what was just tapped laid over.
 * Stands in for `select: useHuntStarts()` on `useHunts` until hunts.ts takes it (#88, #92).
 */
export function useShownHunts(): Hunt[] | undefined {
  const hunts = useHunts()
  const { all } = useStarts<Hunt[]>(["hunts"])
  return useMemo(() => (all.length ? withStarts(hunts.data, all) : hunts.data), [hunts.data, all])
}

/** The hunt going for this album, matched without regard to case (as the server does). */
export function huntFor(hunts: Hunt[] | undefined, artist: string, album: string): Hunt | undefined {
  const a = artist.toLowerCase()
  const t = album.toLowerCase()
  return hunts?.find(
    (h) => h.status !== "done" && h.status !== "cancelled" && h.artist.toLowerCase() === a && h.album.toLowerCase() === t,
  )
}

export function useShownHuntFor(artist: string, album: string): Hunt | undefined {
  return huntFor(useShownHunts(), artist, album)
}
