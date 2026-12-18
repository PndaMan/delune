import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { ApiError, errorText, toApiError } from "@/lib/api"
import type { Diary, DiaryAlbum, DiaryEntry, RatingConflict, RatingSide } from "@/lib/api.generated"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import { toast } from "@/lib/toast"

export type { Diary, DiaryAlbum, DiaryEntry, DiarySong, RatingConflict, RatingSide } from "@/lib/api.generated"

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? { accept: "application/json" } : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

/** Delune can't reach the person's Navidrome ratings; signing in again usually fixes it. */
export const isCantRate = (error: unknown) => error instanceof ApiError && error.code === "cant-rate"

// ---- Pure helpers (tested in test/diary.test.ts) ----

export type MonthGroup = { key: string; label: string; entries: DiaryEntry[] }

/**
 * Entries grouped by the month they were logged, newest first. A month in the
 * current year is just its name ("December"); older ones carry the year.
 */
export function groupByMonth(entries: DiaryEntry[], now: Date = new Date()): MonthGroup[] {
  const groups: MonthGroup[] = []
  const sorted = [...entries].sort((a, b) => b.logged_at - a.logged_at)
  for (const entry of sorted) {
    const date = new Date(entry.logged_at * 1000)
    const key = `${date.getFullYear()}-${date.getMonth()}`
    let group = groups.at(-1)
    if (group?.key !== key) {
      const month = date.toLocaleDateString("en-GB", { month: "long" })
      const label = date.getFullYear() === now.getFullYear() ? month : `${month} ${date.getFullYear()}`
      group = { key, label, entries: [] }
      groups.push(group)
    }
    group.entries.push(entry)
  }
  return groups
}

/** The day of the month and a short weekday, for a diary row: `{ day: 17, weekday: "Wed" }`. */
export function dayOf(at: number): { day: number; weekday: string } {
  const date = new Date(at * 1000)
  return { day: date.getDate(), weekday: date.toLocaleDateString("en-GB", { weekday: "short" }) }
}

/** "Logged 17 Dec", with the year when it isn't this one. */
export function loggedLine(at: number, now: Date = new Date()): string {
  const date = new Date(at * 1000)
  const sameYear = date.getFullYear() === now.getFullYear()
  return `Logged ${date.toLocaleDateString("en-GB", { day: "numeric", month: "short", ...(sameYear ? {} : { year: "numeric" }) })}`
}

/**
 * The stars to show for an album: its own rating, or failing that the suggestion
 * (shown faded, never applied). Null when there's neither.
 */
export function shownStars(item: { rating: number | null; suggested: number | null }): {
  value: number
  suggested: boolean
} | null {
  if (item.rating) return { value: clampStars(item.rating), suggested: false }
  if (item.suggested) return { value: clampStars(item.suggested), suggested: true }
  return null
}

export const clampStars = (n: number) => Math.max(0, Math.min(5, Math.round(n)))

// ---- Queries ----

export function useDiary() {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["diary"],
    queryFn: () => call<Diary>("GET", "/diary"),
    refetchInterval: fallback(live, 60_000),
  })
}

export function useDiaryAlbum(albumId: string) {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["diary", "album", albumId],
    queryFn: () => call<DiaryAlbum>("GET", `/diary/albums/${encodeURIComponent(albumId)}`),
    refetchInterval: fallback(live, 60_000),
  })
}

export function useRatingConflicts(enabled: boolean) {
  return useQuery({
    queryKey: ["diary", "conflicts"],
    enabled,
    queryFn: () => call<RatingConflict[]>("GET", "/diary/conflicts"),
  })
}

function ratingFailed(error: unknown) {
  toast(isCantRate(error) ? "Can't reach your Navidrome ratings." : errorText(error), "error")
}

export function useRateAlbum(albumId: string) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (rating: number) =>
      call<DiaryAlbum>("PUT", `/diary/albums/${encodeURIComponent(albumId)}/rating`, { rating }),
    onSuccess: (album) => {
      client.setQueryData(["diary", "album", albumId], album)
      void client.invalidateQueries({ queryKey: ["diary"], exact: true })
    },
    onError: (error) => {
      ratingFailed(error)
      void client.invalidateQueries({ queryKey: ["diary"] })
    },
  })
}

export function useRateSong(albumId: string) {
  const client = useQueryClient()
  const key = ["diary", "album", albumId]
  return useMutation({
    mutationFn: ({ songId, rating }: { songId: string; rating: number }) =>
      call<void>("PUT", `/diary/songs/${encodeURIComponent(songId)}/rating`, { rating }),
    // The star lands at once; a failure puts it back.
    onMutate: ({ songId, rating }) => {
      const before = client.getQueryData<DiaryAlbum>(key)
      if (before) {
        client.setQueryData<DiaryAlbum>(key, {
          ...before,
          songs: before.songs.map((s) => (s.id === songId ? { ...s, rating } : s)),
        })
      }
      return { before }
    },
    onError: (error, _vars, context) => {
      if (context?.before) client.setQueryData(key, context.before)
      ratingFailed(error)
    },
    // The suggestion follows the song average, so ask again.
    onSettled: () => void client.invalidateQueries({ queryKey: ["diary"] }),
  })
}

export function useResolveConflict() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ id, keep }: { id: string; keep: RatingSide }) =>
      call<void>("POST", `/diary/conflicts/${encodeURIComponent(id)}/resolve`, { keep }),
    onSuccess: (_void, { id }) => {
      client.setQueryData<RatingConflict[]>(["diary", "conflicts"], (list) => list?.filter((c) => c.id !== id))
    },
    onError: (error) => {
      // 409: it changed meanwhile; the fresh list shows where it stands.
      if (!(error instanceof ApiError && error.status === 409)) toast(errorText(error), "error")
    },
    onSettled: () => void client.invalidateQueries({ queryKey: ["diary"] }),
  })
}
