import { useQueryClient } from "@tanstack/react-query"
import { useEffect, useSyncExternalStore } from "react"

import { applyTopic, reconnectDelay } from "@/lib/live-topics"

/**
 * Keep the screen up to date without polling: the server names what changed on
 * `/api/v1/events` and we refresh just that. When the stream drops we reconnect
 * with backoff (sooner when the tab comes back or the network returns), and a
 * reconnect refreshes everything on screen in case something was missed. Queries
 * poll only while the stream is down: see {@link useStreamLive}.
 */

let live = false
const listeners = new Set<() => void>()

function setLive(next: boolean) {
  if (live === next) return
  live = next
  for (const listener of listeners) listener()
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}

/** Whether the events stream is open, so queries can stop polling. */
export function useStreamLive(): boolean {
  return useSyncExternalStore(
    subscribe,
    () => live,
    () => false,
  )
}

export function useLiveUpdates(enabled: boolean) {
  const client = useQueryClient()
  useEffect(() => {
    if (!enabled) return
    let source: EventSource | undefined
    let timer: number | undefined
    let attempt = 0
    let openedBefore = false
    let stopped = false

    const connect = () => {
      window.clearTimeout(timer)
      timer = undefined
      source?.close()
      const next = new EventSource("/api/v1/events")
      source = next
      next.onopen = () => {
        attempt = 0
        setLive(true)
        // Anything that changed while the stream was down. The first open needs
        // nothing: the screen has only just fetched.
        if (openedBefore) void client.invalidateQueries()
        openedBefore = true
      }
      next.onmessage = (event: MessageEvent<string>) => applyTopic(client, event.data)
      next.onerror = () => {
        setLive(false)
        // The browser would retry at its own pace, or give up for good after an
        // error answer. Take over, backing off while the server doesn't answer.
        next.close()
        if (stopped || timer !== undefined) return
        timer = window.setTimeout(connect, reconnectDelay(attempt++))
      }
    }

    // Back on screen, or back online: don't wait out the backoff.
    const wake = () => {
      if (stopped || live || document.visibilityState !== "visible") return
      attempt = 0
      connect()
    }

    connect()
    window.addEventListener("online", wake)
    document.addEventListener("visibilitychange", wake)
    return () => {
      stopped = true
      window.clearTimeout(timer)
      window.removeEventListener("online", wake)
      document.removeEventListener("visibilitychange", wake)
      source?.close()
      setLive(false)
    }
  }, [client, enabled])
}
