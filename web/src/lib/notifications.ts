import { hashKey, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useCallback } from "react"

import { errorText, toApiError } from "@/lib/api"
import { toast, undoable } from "@/lib/toast"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"

export type NotificationKind =
  | "request-new"
  | "request-approved"
  | "request-declined"
  | "review-ready"
  | "download-failed"
  | "imported"
  | "new-release"
  | "pick-a-copy"
  | "server-problem"
  | "playlist-done"
  | "free-flac"
  | "concert"
  | "diary-added"
  | "upgrade-found"

export type Notification = {
  id: string
  kind: NotificationKind
  at: number
  title: string
  detail: string | null
  link: string | null
  read: boolean
  artist: string | null
  album: string | null
  cover: string | null
  actor: string | null
  actor_avatar: number | null
  hunt: string | null
  pick: string | null
}

export type Notifications = { unread: number; items: Notification[] }

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

export function useNotifications() {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["notifications"],
    queryFn: () => call<Notifications>("GET", "/notifications"),
    refetchInterval: fallback(live, 20_000),
  })
}

export function useMarkRead() {
  const client = useQueryClient()
  return useMutation({
    /** Marks everything read when `ids` is missing. */
    mutationFn: (ids?: string[]) => call<Notifications>("POST", "/notifications/read", { ids: ids ?? null }),
    onSuccess: (next) => client.setQueryData(["notifications"], next),
  })
}

/**
 * Clear: empty at once, with Undo in a toast instead of a question (Mail). The server clears when
 * the toast goes; a refetch meanwhile stays empty.
 */
export function useClearNotifications() {
  const client = useQueryClient()
  return useCallback(() => {
    const key = ["notifications"]
    const before = client.getQueryData<Notifications>(key)
    const gone = new Set((before?.items ?? []).map((n) => n.id))
    const without = (data: Notifications): Notifications => {
      const items = data.items.filter((n) => !gone.has(n.id))
      return { unread: items.filter((n) => !n.read).length, items }
    }
    let unsubscribe = () => {}
    undoable({
      message: "Cleared",
      apply: () => {
        void client.cancelQueries({ queryKey: key })
        if (before) client.setQueryData(key, without(before))
        unsubscribe = client.getQueryCache().subscribe((event) => {
          if (event.type !== "updated" || event.action.type !== "success" || event.action.manual) return
          if (event.query.queryHash !== hashKey(key) || !event.query.state.data) return
          client.setQueryData(key, without(event.query.state.data as Notifications))
        })
      },
      revert: () => {
        unsubscribe()
        if (before) client.setQueryData(key, before)
        void client.invalidateQueries({ queryKey: key })
      },
      commit: async () => {
        try {
          await call<void>("DELETE", "/notifications")
        } finally {
          unsubscribe()
          void client.invalidateQueries({ queryKey: key })
        }
      },
      onError: (error) => toast(errorText(error), "error"),
    })
  }, [client])
}
