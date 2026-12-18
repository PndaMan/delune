import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type { Concert, Concerts, Explore, Hunt, HuntBatch, Upgrades } from "@/lib/api.generated"

export type { Concert, Concerts, UpgradeAlbum, Upgrades } from "@/lib/api.generated"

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

export function useUpgrade() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => call<Hunt>("POST", `/library/upgrades/${encodeURIComponent(id)}`),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["hunts"] }),
  })
}

export function useUpgradeAll() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: () => call<HuntBatch>("POST", "/library/upgrades/all"),
    onSuccess: () => void client.invalidateQueries({ queryKey: ["hunts"] }),
  })
}

/** `2027-03-14` and `20:00` as "Sun 14 Mar, 20:00". */
export function concertWhen(concert: Concert) {
  const date = new Date(`${concert.date}T12:00:00`)
  const day = date.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })
  return concert.time ? `${day}, ${concert.time}` : day
}
