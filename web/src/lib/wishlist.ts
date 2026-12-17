import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { type Candidate, toApiError } from "@/lib/api"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { useRemoval, withoutId } from "@/lib/removal"

export type MinQuality = "any" | "lossless" | "hi-res"

export type WishlistItem = {
  id: string
  query: string
  track: string | null
  playlist: string | null
  added_by: string
  added_at: number
  auto_download: boolean
  min_quality: MinQuality
  paused: boolean
  last_searched: number | null
  last_matches: number
  best: Candidate | null
  download_id: string | null
  /** Same-origin address of the album's cover. The server always sets it. */
  cover: string | null
}

export const MIN_QUALITY_LABELS: Record<MinQuality, string> = {
  any: "Any quality",
  lossless: "Lossless",
  "hi-res": "Hi-res only",
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1/wishlist${path}`, {
    method,
    headers: body === undefined ? { accept: "application/json" } : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

export function useWishlist() {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["wishlist"],
    queryFn: () => call<WishlistItem[]>("GET", ""),
    refetchInterval: fallback(live, 30_000),
  })
}

export function useAddToWishlist() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (item: { query: string; auto_download?: boolean; min_quality?: MinQuality; cover?: string | null }) =>
      call<WishlistItem>("POST", "", item),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["wishlist"] }),
  })
}

export function useUpdateWishlist() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ id, ...change }: { id: string; auto_download?: boolean; min_quality?: MinQuality; paused?: boolean }) =>
      call<WishlistItem>("PATCH", `/${encodeURIComponent(id)}`, change),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["wishlist"] }),
  })
}

export function useRemoveFromWishlist() {
  return useRemoval({
    queryKey: ["wishlist"],
    remove: (id: string) => call<void>("DELETE", `/${encodeURIComponent(id)}`),
    drop: withoutId<WishlistItem>(),
  })
}
