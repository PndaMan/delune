import { toApiError } from "@/lib/api"
import type { Hunt, HuntBatch, HuntRequest } from "@/lib/api.generated"
import { markStarting, useOptimisticStart, useWithStarts } from "@/lib/optimistic"
import { useMe } from "@/lib/session"

/**
 * Hunt actions that show as started the moment they're tapped. They live here, not in hunts.ts,
 * only until UI round 3 is in: then `useHunts` takes `select: useHuntStarts()` and hunts.ts's own
 * start, pick, retry and free-copy hooks become these.
 */

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? { accept: "application/json" } : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

const HUNTS = ["hunts"]

const active = (hunt: Hunt) => hunt.status !== "done" && hunt.status !== "cancelled"

const sameAlbum = (hunt: Hunt, artist: string, album: string) =>
  hunt.artist.toLowerCase() === artist.toLowerCase() && hunt.album.toLowerCase() === album.toLowerCase()

/** The `select` for `useHunts`: hunts just asked for show, looking, until the server's own take over. */
export const useHuntStarts = () => useWithStarts<Hunt[]>(HUNTS)

/** A hunt as it looks the moment it's asked for: looking for the best copy. */
export function placeholderHunt(request: HuntRequest, requestedBy: string): Hunt {
  return markStarting({
    id: `starting:${request.artist}\u0000${request.album}`,
    artist: request.artist,
    album: request.album,
    year: request.year,
    cover: request.cover,
    tracks: request.tracks,
    requested_by: requestedBy,
    created_at: Math.floor(Date.now() / 1000),
    status: "searching",
    min_quality: request.min_quality,
    attempts: [],
    options: [],
    download_id: null,
    playlist: request.playlist,
    message: null,
    last_searched: null,
    no_flac: false,
    deezer_id: request.deezer_id,
    tracks_guessed: false,
    free_offer: null,
    free_declined: [],
    looking_up: true,
    fallback_tried: false,
    integrations_tried: false,
    integrations_waiting: [],
    kept_options: [],
    target_album: request.target_album,
    only_missing: false,
  })
}

/** The hunts with these albums looking, unless one is already going for it. */
export const withHunts =
  (requests: HuntRequest[], requestedBy: string) =>
  (hunts: Hunt[] = []): Hunt[] => {
    const added: Hunt[] = []
    for (const r of requests) {
      if (![...added, ...hunts].some((h) => active(h) && sameAlbum(h, r.artist, r.album))) {
        added.push(placeholderHunt(r, requestedBy))
      }
    }
    return added.length ? [...added, ...hunts] : hunts
  }

/** One hunt changed in place while the server works on it. */
export const withHunt =
  (id: string, change: (hunt: Hunt) => Partial<Hunt>) =>
  (hunts: Hunt[] | undefined): Hunt[] | undefined =>
    hunts?.map((h) => (h.id === id ? markStarting({ ...h, ...change(h) }) : h))

/** A failed hunt in the reply, as its reason. Today's server never sends one; a later one may. */
export function huntFailure(hunt: unknown): string | null {
  const h = hunt as { status?: string; reason?: string | null; message?: string | null } | null | undefined
  return h?.status === "failed" ? (h.reason ?? h.message ?? "Couldn't start.") : null
}

export function useStartHunt() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: HUNTS,
    start: (request: HuntRequest) => call<Hunt>("POST", "/hunts", request),
    show: (request) => withHunts([request], me.username),
    label: (request) => request.album,
    key: (request) => `${request.artist}\u0000${request.album}`.toLowerCase(),
    failed: huntFailure,
  })
}

export function useStartHunts() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: HUNTS,
    start: (requests: HuntRequest[]) => call<HuntBatch>("POST", "/hunts/batch", requests),
    show: (requests) => withHunts(requests, me.username),
    label: (requests) => (requests.length === 1 ? requests[0].album : `${requests.length} albums`),
  })
}

export function usePickCopy() {
  return useOptimisticStart({
    queryKey: HUNTS,
    start: ({ id, candidate_id }: { id: string; candidate_id: string }) =>
      call<Hunt>("POST", `/hunts/${encodeURIComponent(id)}/pick`, { candidate_id }),
    show: ({ id }) => withHunt(id, () => ({ status: "downloading", message: null })),
    failed: huntFailure,
    alsoRefresh: [{ queryKey: ["downloads"] }, { queryKey: ["playlists"] }],
  })
}

export function useRetryHunt() {
  return useOptimisticStart({
    queryKey: HUNTS,
    start: (id: string) => call<Hunt>("POST", `/hunts/${encodeURIComponent(id)}/retry`),
    show: (id) => withHunt(id, () => ({ status: "searching", message: null })),
    failed: huntFailure,
  })
}

/** Get the free copy on offer (Internet Archive): it goes to Review like any other copy. */
export function useGetFree() {
  return useOptimisticStart({
    queryKey: HUNTS,
    start: (id: string) => call<Hunt>("POST", `/hunts/${encodeURIComponent(id)}/free`),
    show: (id) => withHunt(id, () => ({ status: "downloading", free_offer: null, message: null })),
    failed: huntFailure,
    alsoRefresh: [{ queryKey: ["downloads"] }],
  })
}

/** Not now: that source isn't offered for this album again. The hunt keeps watching Soulseek. */
export function useDeclineFree() {
  return useOptimisticStart({
    queryKey: HUNTS,
    start: (id: string) => call<Hunt>("DELETE", `/hunts/${encodeURIComponent(id)}/free`),
    show: (id) =>
      withHunt(id, (h) => ({
        free_offer: null,
        free_declined: h.free_offer ? [...h.free_declined, h.free_offer.source] : h.free_declined,
      })),
  })
}
