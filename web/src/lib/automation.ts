import { useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type { AlbumFollow } from "@/lib/api.generated"
import { markStarting, useOptimisticStart, useWithStarts } from "@/lib/optimistic"
import { useMe } from "@/lib/session"
import type { MinQuality } from "@/lib/wishlist"
import { type Removal, undoableRemoval } from "@/lib/removal"
import { currentToasts, dismiss } from "@/lib/toast"

export type PreferredQuality = "highest" | "cd"

export type AutomationSettings = {
  quality_upgrades: boolean
  upgrade_to: MinQuality
  auto_download: boolean
  /** Which complete copy album hunts take first. */
  preferred_quality: PreferredQuality
}

export type Follow = {
  artist: string
  deezer_id: number
  picture: string | null
  added_by: string
  since: number
  last_checked: number | null
  /** Releases already put on the wishlist. */
  seen: number[]
}

/**
 * An artist's name as follows compare it: Deezer's spelling ("Beyoncé", "AC/DC") counts as
 * the one asked for ("beyonce", "ACDC").
 */
export function artistKey(name: string): string {
  return name
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^\p{L}\p{N}]/gu, "")
}

/** The follow of `artist` in `follows`, by name. */
export function followOf(follows: Follow[] | undefined, artist: string): Follow | undefined {
  const key = artistKey(artist)
  return key ? (follows ?? []).find((f) => artistKey(f.artist) === key) : undefined
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? { accept: "application/json" } : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

export const saveAutomation = (next: AutomationSettings) => call<AutomationSettings>("PUT", "/automation", next)

export function useAutomation() {
  const settings = useQuery({ queryKey: ["automation"], queryFn: () => call<AutomationSettings>("GET", "/automation") })
  return { settings }
}

export function useFollows() {
  const select = useWithStarts<Follow[]>(["follows"])
  return useQuery({ queryKey: ["follows"], queryFn: () => call<Follow[]>("GET", "/follows"), select })
}

/** Placeholder ids are below zero, so they never meet a Deezer id. */
let nextPlaceholder = -1

/** Following shows at once; the server finds the artist on Deezer meanwhile. */
export function useFollow() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: ["follows"],
    start: (artist: string) => call<Follow>("POST", "/follows", { artist }),
    show: (artist) => {
      const placeholder = markStarting<Follow>({
        artist,
        deezer_id: nextPlaceholder--,
        picture: null,
        added_by: me.username,
        since: Math.floor(Date.now() / 1000),
        last_checked: null,
        seen: [],
      })
      return (list: Follow[] = []) => (followOf(list, artist) ? list : [placeholder, ...list])
    },
    label: (artist) => artist,
    key: (artist) => artistKey(artist),
  })
}

/**
 * Unfollowing is Mail's delete: the button turns off at once with Undo in a toast, and the server
 * hears when the toast goes. Following again while Undo is still up is the Undo.
 */
export function useUnfollow() {
  return useUndoableUnfollow({
    queryKey: ["follows"],
    remove: (id: number) => call<void>("DELETE", `/follows/${id}`),
    drop: (list: Follow[], id: number) => list.filter((f) => f.deezer_id !== id),
  })
}

/** The Undo still on screen for each unfollow, by its follow's key. */
const unfollowing = new Map<string, { toast: number; undo: () => void }>()

function useUndoableUnfollow<T>(removal: Removal<number, T>) {
  const client = useQueryClient()
  return {
    /** Unfollow `id`; `key` names what was followed, `message` is the toast. */
    remove: (id: number, key: string, message: string) => {
      undoableRemoval(client, removal, id, message)
      const shown = currentToasts().at(-1)
      if (shown?.undo && shown.action) unfollowing.set(key, { toast: shown.id, undo: shown.action.run })
    },
    /** Takes back an unfollow whose Undo is still showing; false when there's none. */
    undo: (key: string) => {
      const waiting = unfollowing.get(key)
      unfollowing.delete(key)
      if (!waiting || !currentToasts().some((t) => t.id === waiting.toast)) return false
      waiting.undo()
      dismiss(waiting.toast)
      return true
    },
  }
}

export type { AlbumFollow }

/** Albums kept complete: what's missing, and anything added later, goes on the wishlist. */
export function useAlbumFollows() {
  const select = useWithStarts<AlbumFollow[]>(["follows", "albums"])
  return useQuery({
    queryKey: ["follows", "albums"],
    queryFn: () => call<AlbumFollow[]>("GET", "/follows/albums"),
    select,
  })
}

export function useFollowAlbum() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: ["follows", "albums"],
    start: (album: { artist: string; album: string }) => call<AlbumFollow>("POST", "/follows/albums", album),
    show: ({ artist, album }) => {
      const placeholder = markStarting<AlbumFollow>({
        id: nextPlaceholder--,
        artist,
        title: album,
        cover: null,
        added_by: me.username,
        since: Math.floor(Date.now() / 1000),
        last_checked: null,
        tracks: 0,
        queued: [],
      })
      const same = (f: AlbumFollow) =>
        f.artist.toLowerCase() === artist.toLowerCase() && f.title.toLowerCase() === album.toLowerCase()
      return (list: AlbumFollow[] = []) => (list.some(same) ? list : [placeholder, ...list])
    },
    label: ({ album }) => album,
    key: ({ artist, album }) => `${artist}\u0000${album}`.toLowerCase(),
    alsoRefresh: [{ queryKey: ["follows"] }, { queryKey: ["wishlist"] }],
  })
}

export function useUnfollowAlbum() {
  return useUndoableUnfollow({
    queryKey: ["follows", "albums"],
    remove: (id: number) => call<void>("DELETE", `/follows/albums/${id}`),
    drop: (list: AlbumFollow[], id: number) => list.filter((f) => f.id !== id),
    alsoRefresh: [["follows"]],
  })
}
