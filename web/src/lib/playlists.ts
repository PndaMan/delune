import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type {
  MissingState,
  PlaylistAlbum,
  SavedAlbum,
  SavedPlaylist,
  SavedPlaylistSummary,
  SavedSong,
} from "@/lib/api.generated"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { useRemoval, withoutId } from "@/lib/removal"
import { useMe } from "@/lib/session"

export type {
  MissingState,
  SavedAlbum,
  SavedPlaylist,
  SavedPlaylistGet,
  SavedPlaylistSummary,
  SavedSong,
  SavePlaylistRequest,
} from "@/lib/api.generated"

async function call<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    signal,
    headers: body === undefined ? { accept: "application/json" } : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

/** Where each state goes on the Missing screen. */
export type MissingGroup = "available" | "on-the-way" | "unavailable"

export const GROUP_OF: Record<MissingState, MissingGroup> = {
  "not-started": "available",
  "free-flac": "available",
  bandcamp: "available",
  looking: "on-the-way",
  downloading: "on-the-way",
  review: "on-the-way",
  "no-flac": "unavailable",
  "no-full-copy": "unavailable",
  "not-found": "unavailable",
}

/** What "Get all" covers: nothing that needs a choice or a trip to another site. */
export const getsAll = (album: SavedAlbum) => album.state === "not-started" || album.state === "free-flac"

/** Songs the library lacks, as plain "Title - Artist" lines. */
export function missingList(playlist: SavedPlaylist): string {
  return playlist.songs
    .filter((s) => !s.in_library)
    .map((s) => (s.artist ? `${s.title} - ${s.artist}` : s.title))
    .join("\n")
}

/** A song's state: its album's, or not found when it has none. */
export function songState(playlist: SavedPlaylist, song: SavedSong): MissingState | null {
  if (song.in_library) return null
  if (song.album === null) return "not-found"
  return playlist.albums[song.album]?.state ?? "not-found"
}

/** The covers a playlist's mosaic uses: its first four albums with art. */
export const mosaicOf = (playlist: SavedPlaylist) => playlist.albums.map((a) => a.cover).filter(Boolean).slice(0, 4)

/** Whether whoever is looking may get albums for this playlist (admins read others' as-is). */
export function useMayGet(playlist: SavedPlaylist): boolean {
  const me = useMe()
  return playlist.owner === me.username && me.permissions.search && me.permissions.download
}

const busy = (p: SavedPlaylist | undefined) =>
  !!p?.albums.some((a) => a.state === "looking" || a.state === "downloading")

export function useSavedPlaylists() {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["playlists"],
    queryFn: ({ signal }) => call<SavedPlaylistSummary[]>("GET", "/playlists/saved", undefined, signal),
    refetchInterval: fallback(live, 30_000),
  })
}

export function useSavedPlaylist(id: string | null) {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["playlists", id],
    enabled: !!id,
    queryFn: ({ signal }) =>
      call<SavedPlaylist>("GET", `/playlists/saved/${encodeURIComponent(id ?? "")}`, undefined, signal),
    // Events move it along; without them, poll while something is on its way.
    refetchInterval: (query) => fallback(live, busy(query.state.data) ? 3_000 : 30_000),
  })
}

/** Save a pasted playlist; saving the same link again updates it. */
export function useSavePlaylist() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: (body: { url: string; albums: PlaylistAlbum[] }) => call<SavedPlaylist>("POST", "/playlists/saved", body),
    onSuccess: (playlist) => {
      client.setQueryData(["playlists", playlist.id], playlist)
      void client.invalidateQueries({ queryKey: ["playlists"], exact: true })
    },
  })
}

/** Get some of a playlist's albums, by index; none means everything "Get all" covers. */
export function useGetMissing(id: string) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (albums: number[]) =>
      call<SavedPlaylist>("POST", `/playlists/saved/${encodeURIComponent(id)}/get`, { albums }),
    onSuccess: (playlist) => {
      client.setQueryData(["playlists", id], playlist)
      void client.invalidateQueries({ queryKey: ["playlists"], exact: true })
      void client.invalidateQueries({ queryKey: ["hunts"] })
    },
  })
}

export function useRemovePlaylist() {
  return useRemoval({
    queryKey: ["playlists"],
    remove: ({ id, navidrome }: { id: string; navidrome: boolean }) =>
      call<void>("DELETE", `/playlists/saved/${encodeURIComponent(id)}?navidrome=${navidrome}`),
    drop: (list: SavedPlaylistSummary[], { id }) => withoutId<SavedPlaylistSummary>()(list, id),
  })
}
