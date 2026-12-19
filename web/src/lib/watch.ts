import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type {
  Concert,
  Concerts,
  Explore,
  Hunt,
  HuntBatch,
  ShelfPage,
  UpgradeAlbum,
  Upgrades,
} from "@/lib/api.generated"
import { huntFailure, withHunts } from "@/lib/hunt-starts"
import { huntRequest } from "@/lib/hunts"
import { useOptimisticStart } from "@/lib/optimistic"
import { useMe } from "@/lib/session"

export type { Concert, Concerts, Shelf, ShelfItem, UpgradeAlbum, Upgrades } from "@/lib/api.generated"

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? { accept: "application/json" } : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

/** Your Explore: the web shows its new releases and concerts on the home screen. */
export function useExplore(enabled = true) {
  return useQuery({
    queryKey: ["explore"],
    queryFn: () => call<Explore>("GET", "/explore"),
    enabled,
    staleTime: 5 * 60_000,
    retry: false,
  })
}

/** One of your shelves, a page at a time from the server; `next` is the cursor for the page after. */
export function useShelfPages(id: string) {
  return useInfiniteQuery({
    queryKey: ["explore", "shelf", id],
    queryFn: ({ pageParam }) =>
      call<ShelfPage>(
        "GET",
        `/explore/shelf/${encodeURIComponent(id)}${pageParam ? `?cursor=${encodeURIComponent(pageParam)}` : ""}`,
      ),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next,
    staleTime: 10 * 60_000,
    retry: false,
  })
}

/** Your concert city and the concerts near it; only an artist's when `artist` is given. */
export function useConcerts(artist?: string) {
  return useQuery({
    queryKey: ["explore", "concerts", artist ?? null],
    queryFn: () => call<Concerts>("GET", artist ? `/concerts?artist=${encodeURIComponent(artist)}` : "/concerts"),
    staleTime: 10 * 60_000,
    retry: false,
  })
}

export function useSetConcertCity() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (city: string | null) => call<Concerts>("PUT", "/concerts/city", { city }),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["explore"] }),
  })
}

/** Library albums a better copy could replace. Only people who may approve can see them. */
export function useUpgrades(enabled = true) {
  return useQuery({
    queryKey: ["automation", "upgrades"],
    queryFn: () => call<Upgrades>("GET", "/library/upgrades"),
    enabled,
    retry: false,
  })
}

const UPGRADES = ["automation", "upgrades"]

/** An upgrade as the hunt it starts, looking for a better copy. */
const upgradeHunt = (album: UpgradeAlbum) =>
  huntRequest({ artist: album.artist, album: album.title, year: album.year, cover: album.cover, again: true })

/** Upgrades show as hunts at once, so the album reads as looking for a better copy straight away. */
export function useUpgrade() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: ["hunts"],
    start: (id: string) => call<Hunt>("POST", `/library/upgrades/${encodeURIComponent(id)}`),
    show: (id, cache) => {
      const album = cache.getQueryData<Upgrades>(UPGRADES)?.albums.find((a) => a.id === id)
      return withHunts(album ? [upgradeHunt(album)] : [], me.username)
    },
    failed: huntFailure,
    alsoRefresh: [{ queryKey: UPGRADES }],
  })
}

export function useUpgradeAll() {
  const me = useMe()
  return useOptimisticStart({
    queryKey: ["hunts"],
    start: () => call<HuntBatch>("POST", "/library/upgrades/all"),
    show: (_vars: void, cache) =>
      withHunts((cache.getQueryData<Upgrades>(UPGRADES)?.albums ?? []).map(upgradeHunt), me.username),
    key: () => "all",
    alsoRefresh: [{ queryKey: UPGRADES }],
  })
}

/** `2027-03-14` and `20:00` as "Sun 14 Mar, 20:00". */
export function concertWhen(concert: Concert) {
  const date = new Date(`${concert.date}T12:00:00`)
  const day = date.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })
  return concert.time ? `${day}, ${concert.time}` : day
}
