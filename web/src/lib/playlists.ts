import { useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type {
  MissingState,
  PlaylistAlbum,
  PlaylistAlbums,
  SavedAlbum,
  SavedPlaylist,
  SavedPlaylistSummary,
  SavedSong,
} from "@/lib/api.generated"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { markStarting, useOptimisticStart, useWithStarts } from "@/lib/optimistic"
import { useRemoval, useUndoableRemoval, withoutId } from "@/lib/removal"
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
  const select = useWithStarts<SavedPlaylistSummary[]>(["playlists"])
  return useQuery({
    queryKey: ["playlists"],
    queryFn: ({ signal }) => call<SavedPlaylistSummary[]>("GET", "/playlists/saved", undefined, signal),
    select,
    refetchInterval: fallback(live, 30_000),
  })
}

export function useSavedPlaylist(id: string | null) {
  const live = useStreamLive()
  const select = useWithStarts<SavedPlaylist>(["playlists", id])
  return useQuery({
    queryKey: ["playlists", id],
    select,
    enabled: !!id,
    queryFn: ({ signal }) =>
      call<SavedPlaylist>("GET", `/playlists/saved/${encodeURIComponent(id ?? "")}`, undefined, signal),
    // Events move it along; without them, poll while something is on its way.
    refetchInterval: (query) => fallback(live, busy(query.state.data) ? 3_000 : 30_000),
  })
}

/** A saved playlist as it looks the moment it's saved, from what the paste already found. */
export function placeholderPlaylist(
  url: string,
  albums: PlaylistAlbum[],
  found: PlaylistAlbums | undefined,
): SavedPlaylistSummary {
  return markStarting({
    id: `starting:${url}`,
    title: found?.title ?? "",
    provider: found?.provider ?? null,
    songs: found?.songs ?? albums.reduce((n, a) => n + a.songs.length, 0),
    missing: albums.filter((a) => !a.in_library).reduce((n, a) => n + a.songs.length, 0),
    covers: albums.flatMap((a) => (a.cover ? [a.cover] : [])).slice(0, 4),
    created_at: Math.floor(Date.now() / 1000),
  })
}

/** Save a pasted playlist; saving the same link again updates it. */
export function useSavePlaylist() {
  const client = useQueryClient()
  return useOptimisticStart({
    // The paste screen shows why it failed itself.
    quiet: true,
    queryKey: ["playlists"],
    start: (body: { url: string; albums: PlaylistAlbum[] }) => call<SavedPlaylist>("POST", "/playlists/saved", body),
    show: ({ url, albums }, cache) => {
      const found = cache.getQueryData<PlaylistAlbums>(["playlist-albums", url])
      return (list: SavedPlaylistSummary[] = []) =>
        // Saving again updates the one already there, so nothing new shows.
        list.some((p) => p.title && p.title === found?.title)
          ? list
          : [placeholderPlaylist(url, albums, found), ...list]
    },
    label: ({ url }) => client.getQueryData<PlaylistAlbums>(["playlist-albums", url])?.title ?? null,
    key: ({ url }) => url,
    onSuccess: (playlist) => client.setQueryData(["playlists", playlist.id], playlist),
  })
}

/** The albums "Get" covers, by index: these, or everything "Get all" covers when none are given. */
const gotten = (playlist: SavedPlaylist, albums: number[]) =>
  albums.length ? new Set(albums) : new Set(playlist.albums.flatMap((a, i) => (getsAll(a) ? [i] : [])))

/** Get some of a playlist's albums, by index; none means everything "Get all" covers. */
export function useGetMissing(id: string) {
  const client = useQueryClient()
  return useOptimisticStart({
    queryKey: ["playlists", id],
    start: (albums: number[]) =>
      call<SavedPlaylist>("POST", `/playlists/saved/${encodeURIComponent(id)}/get`, { albums }),
    // They show as looking at once; the server's answer says where each really got to.
    show: (albums) => (playlist: SavedPlaylist | undefined) => {
      if (!playlist) return playlist
      const these = gotten(playlist, albums)
      return markStarting({
        ...playlist,
        albums: playlist.albums.map((a, i) =>
          these.has(i) && (a.state === "not-started" || a.state === "free-flac")
            ? markStarting({ ...a, state: "looking" as const })
            : a,
        ),
      })
    },
    alsoRefresh: [{ queryKey: ["playlists"], exact: true }, { queryKey: ["hunts"] }],
    onSuccess: (playlist) => client.setQueryData(["playlists", id], playlist),
  })
}

/** Out of delune with Undo (Navidrome keeps its copy); the server hears when the toast goes. */
export function useUndoableRemovePlaylist() {
  return useUndoableRemoval({
    queryKey: ["playlists"],
    remove: (id: string) => call<void>("DELETE", `/playlists/saved/${encodeURIComponent(id)}?navidrome=false`),
    drop: withoutId<SavedPlaylistSummary>(),
  })
}

/** Out of delune and Navidrome both: Undo can't bring Navidrome's back, so this one asks first. */
export function useRemovePlaylist() {
  return useRemoval({
    queryKey: ["playlists"],
    remove: ({ id, navidrome }: { id: string; navidrome: boolean }) =>
      call<void>("DELETE", `/playlists/saved/${encodeURIComponent(id)}?navidrome=${navidrome}`),
    drop: (list: SavedPlaylistSummary[], { id }) => withoutId<SavedPlaylistSummary>()(list, id),
  })
}
