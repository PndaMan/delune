import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import type {
  Hunt,
  HuntBatch,
  HuntRequest,
  NavidromePlaylist,
  PlaylistAlbums,
} from "@/lib/api.generated"
import { useRemoval, withoutId } from "@/lib/removal"

export type {
  AttemptOutcome,
  Hunt,
  HuntAttempt,
  HuntBatch,
  HuntOption,
  HuntRequest,
  HuntStatus,
  HuntTrack,
  NavidromePlaylist,
  PlaylistAlbum,
  PlaylistAlbums,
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

/** A hunt request with the defaults filled in: any quality, the tracklist looked up by the server. */
export function huntRequest(album: Partial<HuntRequest> & { artist: string; album: string }): HuntRequest {
  return {
    year: null,
    cover: null,
    deezer_id: null,
    tracks: [],
    min_quality: "lossless",
    playlist: null,
    again: false,
    ...album,
  }
}

/** Where a hunt is, in a few words. */
export function huntLabel(hunt: Hunt): string {
  const tries = hunt.attempts.filter((a) => a.outcome !== "running").length
  switch (hunt.status) {
    case "searching":
      return tries ? "Looking for another copy" : "Looking for the best copy"
    case "downloading":
      return tries ? `Trying copy ${tries + 1}` : "Downloading the best copy"
    case "checking":
      return "Checking every track"
    case "review":
      return "Ready to review"
    case "needs-pick":
      return "No perfect copy. Pick one"
    case "watching":
      return hunt.no_flac ? "No FLAC" : "Waiting for a better copy"
    case "done":
      return "In your library"
    case "cancelled":
      return "Stopped"
  }
}

/** Hunts still going: everything except finished and stopped ones. */
export const isActive = (hunt: Hunt) => hunt.status !== "done" && hunt.status !== "cancelled"

export function useHunts() {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["hunts"],
    queryFn: ({ signal }) => call<Hunt[]>("GET", "/hunts", undefined, signal),
    // Events move hunts along; without them, poll while one is busy.
    refetchInterval: (query) =>
      fallback(
        live,
        query.state.data?.some((h) => ["searching", "downloading", "checking"].includes(h.status)) ? 3_000 : 30_000,
      ),
  })
}

/** The active hunt for an album, if one is going. */
export function useHuntFor(artist: string | null | undefined, album: string | null | undefined) {
  const hunts = useHunts()
  const a = artist?.toLowerCase()
  const t = album?.toLowerCase()
  return hunts.data?.find((h) => isActive(h) && h.artist.toLowerCase() === a && h.album.toLowerCase() === t)
}

export function useStartHunt() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (request: HuntRequest) => call<Hunt>("POST", "/hunts", request),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["hunts"] }),
  })
}

export function useStartHunts() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (requests: HuntRequest[]) => call<HuntBatch>("POST", "/hunts/batch", requests),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["hunts"] }),
  })
}

export function usePickCopy() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ id, candidate_id }: { id: string; candidate_id: string }) =>
      call<Hunt>("POST", `/hunts/${encodeURIComponent(id)}/pick`, { candidate_id }),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["hunts"] })
      void client.invalidateQueries({ queryKey: ["downloads"] })
    },
  })
}

export function useRetryHunt() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => call<Hunt>("POST", `/hunts/${encodeURIComponent(id)}/retry`),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["hunts"] }),
  })
}

/** Stop getting an album: gone from the list at once. A copy downloading for it goes too. */
export function useStopHunt() {
  return useRemoval({
    queryKey: ["hunts"],
    remove: (id: string) => call<void>("DELETE", `/hunts/${encodeURIComponent(id)}`),
    drop: withoutId<Hunt>(),
    alsoRefresh: [["downloads"]],
  })
}

/** A playlist as the albums its songs are on. Slow for long playlists: each song is looked up. */
export function usePlaylistAlbums(url: string | null) {
  return useQuery({
    queryKey: ["playlist-albums", url],
    enabled: !!url,
    staleTime: 10 * 60_000,
    queryFn: ({ signal }) =>
      call<PlaylistAlbums>("GET", `/playlists/albums?url=${encodeURIComponent(url ?? "")}`, undefined, signal),
  })
}

/** Make a pasted playlist into a Navidrome playlist; pasting it again updates the same one. */
export function useNavidromePlaylist() {
  return useMutation({
    meta: { quiet: true },
    mutationFn: (url: string) => call<NavidromePlaylist>("POST", "/playlists/navidrome", { url }),
  })
}
