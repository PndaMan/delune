import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { ApiError, errorText, toApiError } from "@/lib/api"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import type {
  FreeOffer,
  FreeSource,
  Hunt,
  HuntBatch,
  HuntRequest,
  NavidromePlaylist,
  PlaylistAlbums,
} from "@/lib/api.generated"
import { plainLine } from "@/lib/plain-reason"
import { useUndoableRemoval, withoutId } from "@/lib/removal"
import { toast } from "@/lib/toast"

export type {
  AttemptOutcome,
  FreeOffer,
  FreeSource,
  Hunt,
  HuntAttempt,
  HuntBatch,
  HuntOption,
  HuntRequest,
  HuntStatus,
  HuntTrack,
  HuntVia,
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
    via: "soulseek",
    target_album: null,
    ...album,
  }
}

/** Who sees "Fetch with <name>": the settings permission and a downloader that's ready (iOS: GetAbilities). */
export function fetchWithName(me: {
  permissions: { settings: boolean }
  external?: { name: string; ready: boolean } | null
}) {
  return me.permissions.settings && me.external?.ready ? me.external.name : null
}

/** Fetch with can still go: no hunt yet, or one waiting on Soulseek that hasn't tried the downloader. */
export function canFetch(hunt: Hunt | undefined): boolean {
  if (!hunt) return true
  // A fetch that missed may go again by hand; only the fallback goes once.
  if (hunt.id.startsWith("starting:") || hunt.download_id) return false
  return hunt.status === "watching" || hunt.status === "needs-pick"
}

/** Soulseek has no copy: nobody shares it, or it couldn't be asked (no account, no connection). (iOS: SearchModel) */
export const soulseekEmpty = (search: { status: string; candidates: readonly unknown[] }) =>
  (search.status === "done" || search.status === "failed") && search.candidates.length === 0

/** Fetch with is the main button when Soulseek has nothing: no copy found, or a hunt waiting with nothing to pick. */
export function fetchLeads(hunt: Hunt | undefined, soulseekEmpty: boolean): boolean {
  if (!hunt) return soulseekEmpty
  return hunt.status === "watching" && (hunt.options.length === 0 || hunt.no_flac)
}

/** Fetch with the outside downloader, through the album's hunt: hand a waiting one over, or start one `via: external`. */
export function useFetchWith() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ hunt, album }: { hunt?: Hunt; album: Partial<HuntRequest> & { artist: string; album: string } }) =>
      hunt && !hunt.id.startsWith("starting:")
        ? call<Hunt>("POST", `/hunts/${encodeURIComponent(hunt.id)}/external`)
        : call<Hunt>("POST", "/hunts", huntRequest({ ...album, via: "external" })),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["hunts"] })
      void client.invalidateQueries({ queryKey: ["downloads"] })
    },
  })
}

/** The outside downloader's fetch running for a hunt that found nothing, if one is. */
export function fetchingWith(hunt: Hunt): string | null {
  const current = hunt.attempts.find((a) => a.job_id !== "" && a.job_id === hunt.download_id)
  return current?.external ?? null
}

/** The outside downloader, when its fallback fetch was the hunt's last try and it didn't work out. */
export function fallbackMissed(hunt: Hunt): string | null {
  const last = hunt.attempts.at(-1)
  return last?.external && last.outcome !== "running" && last.outcome !== "ready" ? last.external : null
}

/** Why the outside downloader's fetch missed, as the server put it: its own words when it said why. */
export function missedReason(hunt: Hunt): string | null {
  return fallbackMissed(hunt) ? hunt.message?.trim() || null : null
}

/** Why the outside downloader missed, in plain words ("SpotiFLAC couldn't find it"). */
export function plainMissed(hunt: Hunt): string | null {
  const name = fallbackMissed(hunt)
  if (!name) return null
  return plainLine(missedReason(hunt), { downloader: name }) ?? `${name} couldn't find it`
}

/** What someone may do on a hunt row. Picking, getting anyway and searching again need search and
 * download (the server refuses the rest with 403); Review's import needs `can_import`. */
export type HuntViewer = { permissions: { search: boolean; download: boolean }; can_import: boolean }

/** No FLAC anywhere, but lossy copies to get anyway. */
export const offersLossy = (hunt: Hunt) => hunt.no_flac && hunt.status === "watching" && hunt.options.length > 0

/** Pick a copy, Get anyway and Search again: the server takes them only with search and download. */
export const mayPickCopies = (me: HuntViewer) => me.permissions.search && me.permissions.download

/** The controls a hunt row shows this person: none they'd be refused. */
export function huntControls(viewer: HuntViewer, hunt: Hunt) {
  const picks = mayPickCopies(viewer)
  const anyway = picks && offersLossy(hunt)
  return {
    /** The copies to pick from, open when the hunt waits on a pick. */
    pick: picks && hunt.status === "needs-pick" && hunt.options.length > 0,
    anyway,
    retry: picks && (hunt.status === "needs-pick" || hunt.status === "watching"),
    /** Find on Soulseek by hand: a search away while it waits with nothing better on offer. */
    findByHand: viewer.permissions.search && hunt.status === "watching" && !hunt.free_offer && !offersLossy(hunt),
    /** Review's import. */
    review: viewer.can_import,
    /** The copies that didn't work out: only for whoever can pick another. */
    tried: picks,
    /** Orange when the pick is theirs to make. */
    waitsOnYou: picks && hunt.status === "needs-pick",
  }
}

/** Where a hunt is, in a few words. Pass who's looking: a pick they can't make is someone else's to do. */
export function huntLabel(hunt: Hunt, viewer?: HuntViewer): string {
  if (viewer && hunt.status === "needs-pick" && !mayPickCopies(viewer)) return "Being looked at"
  if (viewer && hunt.status === "review" && !viewer.can_import) return "Ready"
  const tries = hunt.attempts.filter((a) => a.outcome !== "running").length
  const external = fetchingWith(hunt)
  switch (hunt.status) {
    case "searching":
      return tries ? "Looking for another copy" : "Looking"
    case "downloading":
      if (external) return `Fetching with ${external}`
      return tries ? `Trying copy ${tries + 1}` : "Downloading"
    case "checking":
      return "Checking"
    case "review":
      return "Ready to review"
    case "needs-pick":
      return "Pick a copy"
    case "watching":
      // From the state alone: why it missed is the reason line under it (hunt-plan.ts).
      if (fallbackMissed(hunt)) return "Not found"
      return hunt.no_flac ? "No FLAC" : "Waiting for a better copy"
    case "done":
      return "In your library"
    case "cancelled":
      return "Stopped"
  }
}

/** Searching, downloading or checking: something is happening right now. */
export const isBusy = (hunt: Hunt) => hunt.status === "searching" || hunt.status === "downloading" || hunt.status === "checking"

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

/** What a repeat download says instead of asking first (iOS LibraryCopy.fact). */
export const repeatMessage = (qualityLabel?: string | null) =>
  qualityLabel ? `In your library as ${qualityLabel}` : "In your library"

/**
 * Get best copy. An album the library has already asks nothing: a toast says so, with "Get
 * again" to go ahead (Apple Music and Spotify don't ask before a download). Any other failure is
 * an error toast.
 */
export function useStartHunt() {
  const client = useQueryClient()
  const refresh = () => void client.invalidateQueries({ queryKey: ["hunts"] })
  return useMutation({
    meta: { quiet: true },
    mutationFn: (request: HuntRequest) => call<Hunt>("POST", "/hunts", request),
    onSuccess: refresh,
    onError: (error, request) => {
      if (error instanceof ApiError && error.code === "in-library") {
        const again = () =>
          // The copy goes into the library's album, not beside it.
          void call<Hunt>("POST", "/hunts", {
            ...request,
            again: true,
            target_album: request.target_album ?? { artist: request.artist, album: request.album },
          })
            .then(refresh)
            .catch((e: unknown) => toast(errorText(e), "error"))
        return toast(repeatMessage(), "info", { label: "Get again", run: again })
      }
      toast(errorText(error), "error")
    },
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
      void client.invalidateQueries({ queryKey: ["playlists"] })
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

/** Where a free copy is, as people know it. */
export const FREE_SOURCES: Record<FreeSource, string> = { "internet-archive": "Internet Archive", bandcamp: "Bandcamp" }

/** The free lossless copy on offer, in a few words. */
export function freeLabel(offer: FreeOffer): string {
  return offer.source === "bandcamp" ? "Free on Bandcamp" : `Free FLAC on ${FREE_SOURCES[offer.source]}`
}

/** Only whoever asked for the album, or an admin, may get or decline its free copy. */
export function mayGetFree(me: { username: string; admin: boolean }, hunt: Hunt): boolean {
  return me.admin || me.username === hunt.requested_by
}

/** Get the free copy on offer (Internet Archive): it goes to Review like any other copy. */
export function useGetFree() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => call<Hunt>("POST", `/hunts/${encodeURIComponent(id)}/free`),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["hunts"] })
      void client.invalidateQueries({ queryKey: ["downloads"] })
    },
  })
}

/** Not now: that source isn't offered for this album again. The hunt keeps watching Soulseek. */
export function useDeclineFree() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => call<Hunt>("DELETE", `/hunts/${encodeURIComponent(id)}/free`),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["hunts"] }),
  })
}

/** Stop getting an album: gone from the list at once. A copy downloading for it goes too. */
/**
 * Stop getting it, with Undo: the row goes at once and the server (which throws away a copy
 * downloading for it) hears only when the toast goes, so a slip costs nothing.
 */
export function useStopHunt() {
  return useUndoableRemoval(
    {
      queryKey: ["hunts"],
      remove: (id: string) => call<void>("DELETE", `/hunts/${encodeURIComponent(id)}`),
      drop: withoutId<Hunt>(),
      alsoRefresh: [["downloads"]],
    },
    "Stopped",
  )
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
