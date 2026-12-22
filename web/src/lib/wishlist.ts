import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"

import { type Candidate, toApiError } from "@/lib/api"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { markStarting, useOptimisticStart, useWithStarts } from "@/lib/optimistic"
import { useUndoableRemoval, withoutId } from "@/lib/removal"
import { useMe } from "@/lib/session"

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
  /** The album's artist and title apart, when the server knows them. */
  artist: string | null
  album: string | null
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
  const select = useWithStarts<WishlistItem[]>(["wishlist"])
  return useQuery({
    queryKey: ["wishlist"],
    queryFn: () => call<WishlistItem[]>("GET", ""),
    select,
    refetchInterval: fallback(live, 30_000),
  })
}

export type NewWishlistItem = {
  query: string
  auto_download?: boolean
  min_quality?: MinQuality
  cover?: string | null
  /** The album's artist and title apart, when known (a Deezer result). */
  artist?: string | null
  album?: string | null
}

/** A wishlist item as it looks the moment it's added: not searched yet. */
export function placeholderWish(item: NewWishlistItem, addedBy: string): WishlistItem {
  return markStarting({
    id: `starting:${item.query}`,
    query: item.query,
    track: null,
    playlist: null,
    added_by: addedBy,
    added_at: Math.floor(Date.now() / 1000),
    auto_download: item.auto_download ?? false,
    min_quality: item.min_quality ?? "lossless",
    paused: false,
    last_searched: null,
    last_matches: 0,
    best: null,
    download_id: null,
    cover: item.cover ?? null,
    artist: item.artist ?? null,
    album: item.album ?? null,
  })
}

export function useAddToWishlist() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: ["wishlist"],
    start: (item: NewWishlistItem) => call<WishlistItem>("POST", "", item),
    show: (item) => (list: WishlistItem[] = []) =>
      list.some((w) => w.query.toLowerCase() === item.query.toLowerCase())
        ? list
        : [placeholderWish(item, me.username), ...list],
    label: (item) => item.query,
    key: (item) => item.query.toLowerCase(),
  })
}

type WishChange = { id: string; auto_download?: boolean; min_quality?: MinQuality; paused?: boolean }

/** Pause, resume or change the quality: the row changes at once and goes back if the server says no. */
export function useUpdateWishlist() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ id, ...change }: WishChange) => call<WishlistItem>("PATCH", `/${encodeURIComponent(id)}`, change),
    onMutate: async ({ id, ...change }: WishChange) => {
      await client.cancelQueries({ queryKey: ["wishlist"] })
      const before = client.getQueryData<WishlistItem[]>(["wishlist"])
      client.setQueryData<WishlistItem[]>(["wishlist"], (list) =>
        list?.map((item) => (item.id === id ? { ...item, ...change } : item)),
      )
      return { before }
    },
    onError: (_error, _vars, context) => {
      if (context?.before) client.setQueryData(["wishlist"], context.before)
    },
    onSettled: () => void client.invalidateQueries({ queryKey: ["wishlist"] }),
  })
}

/** Off the wishlist with Undo; the server hears when the toast goes. */
export function useRemoveFromWishlist() {
  return useUndoableRemoval({
    queryKey: ["wishlist"],
    remove: (id: string) => call<void>("DELETE", `/${encodeURIComponent(id)}`),
    drop: withoutId<WishlistItem>(),
  })
}

/** Opens the wishlist over the page you're on (`?wishlist`, held by the app's shell). */
export function useOpenWishlist() {
  const navigate = useNavigate()
  return () => void navigate({ to: ".", search: (old: Record<string, unknown>) => ({ ...old, wishlist: true }) } as never)
}
