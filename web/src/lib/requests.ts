import { useQuery } from "@tanstack/react-query"

import { type DownloadJobRequest, type Me, toApiError } from "@/lib/api"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { markStarting, type OptimisticStart, useOptimisticStart, useWithStarts } from "@/lib/optimistic"
import { useUndoableRemoval, withoutId } from "@/lib/removal"
import { useMe } from "@/lib/session"

const REQUESTS = ["requests"]

export type RequestStatus = "pending" | "declined" | "searching" | "downloading" | "review" | "available" | "failed"

export type MusicRequest = {
  id: string
  requested_by: string
  requested_at: number
  title: string
  artist: string | null
  query: string
  link: string | null
  download: DownloadJobRequest | null
  quality_label: string | null
  note: string | null
  status: RequestStatus
  decided_by: string | null
  decided_at: number | null
  reason: string | null
  download_id: string | null
  wishlist_id: string | null
  /** Same-origin address of the album's cover. The server always sets it. */
  cover: string | null
}

export type NewRequest = {
  title: string
  artist: string | null
  query: string
  link: string | null
  download: DownloadJobRequest | null
  quality_label: string | null
  note: string | null
  /** The album's cover, when this side already has it. */
  cover: string | null
}

export const REQUEST_STATUS: Record<RequestStatus, string> = {
  pending: "Waiting for approval",
  declined: "Declined",
  searching: "Approved, looking for a copy",
  downloading: "Downloading",
  review: "Waiting in review",
  available: "In the library",
  failed: "Download failed",
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

export function useRequests() {
  const live = useStreamLive()
  // Requests just made or decided show so at once, until the server's own take over.
  const select = useWithStarts<MusicRequest[]>(REQUESTS)
  return useQuery({
    queryKey: REQUESTS,
    select,
    queryFn: () => call<MusicRequest[]>("GET", "/requests"),
    refetchInterval: fallback(live, 10_000),
  })
}

/** A request as it looks the moment it's sent: waiting for approval. */
export function placeholderRequest(request: NewRequest, requestedBy: string): MusicRequest {
  return markStarting({
    id: `starting:${request.query.toLowerCase()}`,
    requested_by: requestedBy,
    requested_at: Math.floor(Date.now() / 1000),
    title: request.title,
    artist: request.artist,
    query: request.query,
    link: request.link,
    download: request.download,
    quality_label: request.quality_label,
    note: request.note,
    status: "pending",
    decided_by: null,
    decided_at: null,
    reason: null,
    download_id: null,
    wishlist_id: null,
    cover: request.cover,
  })
}

const OPEN: RequestStatus[] = ["pending", "searching", "downloading"]

/** The requests with this one added, unless the same thing is already asked for (the server's rule). */
export const withRequest =
  (request: MusicRequest) =>
  (requests: MusicRequest[] = []): MusicRequest[] =>
    requests.some(
      (r) =>
        r.requested_by === request.requested_by &&
        r.query.toLowerCase() === request.query.toLowerCase() &&
        OPEN.includes(r.status),
    )
      ? requests
      : [request, ...requests]

/** A request decided in place: declined, or approved and on its way, while the server works. */
export const withDecision =
  (id: string, approve: boolean, by: string, reason?: string) =>
  (requests: MusicRequest[] | undefined): MusicRequest[] | undefined =>
    requests?.map((r) =>
      r.id === id
        ? markStarting({
            ...r,
            status: approve ? (r.download ? "downloading" : "searching") : "declined",
            decided_by: by,
            decided_at: Math.floor(Date.now() / 1000),
            reason: approve ? null : reason || null,
          })
        : r,
    )

/** Shows in the list the moment it's sent; the screen says why if the server says no. */
export const createRequestOptions = (
  me: Pick<Me, "username">,
): OptimisticStart<NewRequest, MusicRequest, MusicRequest[]> => ({
  queryKey: REQUESTS,
  quiet: true,
  start: (request: NewRequest) => call<MusicRequest>("POST", "/requests", request),
  show: (request) => withRequest(placeholderRequest(request, me.username)),
  label: (request) => request.title,
  key: (request) => request.query.toLowerCase(),
})

export function useCreateRequest() {
  return useOptimisticStart(createRequestOptions(useMe()))
}

/** Approved or declined at once; back as it was, with why, if the server says no. */
export const decideRequestOptions = (
  me: Pick<Me, "username">,
): OptimisticStart<{ id: string; approve: boolean; reason?: string }, MusicRequest, MusicRequest[]> => ({
  queryKey: REQUESTS,
  quiet: true,
  start: ({ id, approve, reason }: { id: string; approve: boolean; reason?: string }) =>
    call<MusicRequest>("POST", `/requests/${encodeURIComponent(id)}/decision`, { approve, reason: reason || null }),
  show: ({ id, approve, reason }) => withDecision(id, approve, me.username, reason),
  key: ({ id }) => id,
  alsoRefresh: [{ queryKey: ["downloads"] }, { queryKey: ["wishlist"] }, { queryKey: ["hunts"] }],
})

export function useDecideRequest() {
  return useOptimisticStart(decideRequestOptions(useMe()))
}

/** Withdraw a request (or remove anyone's, for managers). A search it started stops with it. */
/** Withdraw a request (or, for people who approve, remove anyone's) with Undo. */
export function useRemoveRequest() {
  return useUndoableRemoval({
    queryKey: ["requests"],
    remove: (id: string) => call<void>("DELETE", `/requests/${encodeURIComponent(id)}`),
    drop: withoutId<MusicRequest>(),
    alsoRefresh: [["wishlist"], ["hunts"]],
  })
}
