import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { type DownloadJobRequest, toApiError } from "@/lib/api"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { useRemoval, withoutId } from "@/lib/removal"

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
  return useQuery({
    queryKey: ["requests"],
    queryFn: () => call<MusicRequest[]>("GET", "/requests"),
    refetchInterval: fallback(live, 10_000),
  })
}

/** Put a request the server just answered with into the list now; a fresh list follows. */
function putRequest(client: QueryClient, request: MusicRequest) {
  client.setQueryData<MusicRequest[]>(["requests"], (requests) =>
    requests?.some((r) => r.id === request.id)
      ? requests.map((r) => (r.id === request.id ? request : r))
      : requests && [request, ...requests],
  )
  void client.invalidateQueries({ queryKey: ["requests"] })
}

export function useCreateRequest() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: (request: NewRequest) => call<MusicRequest>("POST", "/requests", request),
    onSuccess: (request) => putRequest(client, request),
  })
}

export function useDecideRequest() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: ({ id, approve, reason }: { id: string; approve: boolean; reason?: string }) =>
      call<MusicRequest>("POST", `/requests/${encodeURIComponent(id)}/decision`, { approve, reason: reason || null }),
    onSuccess: (request) => {
      putRequest(client, request)
      void client.invalidateQueries({ queryKey: ["downloads"] })
      void client.invalidateQueries({ queryKey: ["wishlist"] })
    },
  })
}

/** Withdraw a request (or remove anyone's, for managers). A search it started stops with it. */
export function useRemoveRequest() {
  return useRemoval({
    queryKey: ["requests"],
    remove: (id: string) => call<void>("DELETE", `/requests/${encodeURIComponent(id)}`),
    drop: withoutId<MusicRequest>(),
    alsoRefresh: [["wishlist"]],
  })
}
