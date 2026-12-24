import { useQueryClient } from "@tanstack/react-query"
import { useSyncExternalStore } from "react"

import { errorText, toApiError } from "@/lib/api"
import { toast, undoable } from "@/lib/toast"

/**
 * Not for me on an Explore album (iOS ExploreModel.dismiss): it goes at once, a toast offers Undo,
 * and the server hears only when the toast goes. Then it never comes back, and fewer like it do.
 */

let dismissed = new Set<string>()
const listeners = new Set<() => void>()
const emit = () => listeners.forEach((listener) => listener())
const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}
const set = (item: Dismissible, on: boolean) => {
  const next = new Set(dismissed)
  for (const key of [item.id, albumKey(item.artist, item.album)]) {
    if (on) next.add(key)
    else next.delete(key)
  }
  dismissed = next
  emit()
}

/** An album's key in `useDismissed`, which still holds once Explore has dropped its pick. */
export const albumKey = (artist: string, album: string) => `${artist.trim().toLowerCase()}\u0000${album.trim().toLowerCase()}`

/** The albums said no to on this page load, by pick id and by `albumKey`. */
export function useDismissed(): ReadonlySet<string> {
  return useSyncExternalStore(subscribe, () => dismissed, () => dismissed)
}

export type Dismissible = { id: string; artist: string; album: string; year?: number | null }

/** The album's name rides along, so the server finds a pick it no longer remembers. */
function dismissPath(item: Dismissible): string {
  const hint = new URLSearchParams({ artist: item.artist, album: item.album })
  if (item.year) hint.set("year", String(item.year))
  return `/api/v1/explore/picks/${encodeURIComponent(item.id)}/dismiss?${hint}`
}

export function useNotForMe() {
  const client = useQueryClient()
  return (item: Dismissible) =>
    undoable({
      message: "Fewer like this",
      apply: () => set(item, true),
      revert: () => set(item, false),
      commit: async () => {
        const res = await fetch(dismissPath(item), { method: "POST" })
        if (!res.ok) throw await toApiError(res)
        void client.invalidateQueries({ queryKey: ["explore"] })
      },
      onError: (error) => toast(errorText(error), "error"),
    })
}
