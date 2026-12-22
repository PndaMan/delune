import { useEffect, useSyncExternalStore } from "react"

import { type Candidate, OFFLINE_LINE, type ResolvedLink, type SearchEvent, serverLine, toApiError } from "@/lib/api"
import { readEventStream } from "@/lib/sse"

export type SearchState = {
  status: "idle" | "running" | "done" | "failed"
  query: string | null
  startedAt: number | null
  timeoutSecs: number
  peers: number
  candidates: Candidate[]
  /** Set when the query was a link: what it points at. */
  resolved: ResolvedLink | null
  /** The words actually sent to Soulseek, which differ from the query for links. */
  searchedFor: string | null
  /** What was typed, when the server searched for it with typos fixed instead. */
  correctedFrom: string | null
  /** The typed words with their typos fixed, when `correctedFrom` is set. */
  correctedTo: string | null
  error: string | null
  errorCode: string | null
}

const initial: SearchState = {
  status: "idle",
  query: null,
  startedAt: null,
  timeoutSecs: 20,
  peers: 0,
  candidates: [],
  resolved: null,
  searchedFor: null,
  correctedFrom: null,
  correctedTo: null,
  error: null,
  errorCode: null,
}

type Action =
  | { type: "reset"; query: string | null }
  | { type: "events"; events: SearchEvent[] }
  | { type: "error"; message: string; code: string }

function reducer(state: SearchState, action: Action): SearchState {
  switch (action.type) {
    case "reset":
      return action.query
        ? { ...initial, status: "running", query: action.query, startedAt: Date.now() }
        : initial
    case "error":
      return { ...state, status: "failed", error: action.message, errorCode: action.code }
    case "events": {
      let next = state
      const added: Candidate[] = []
      for (const event of action.events) {
        switch (event.type) {
          case "resolved":
            next = { ...next, resolved: event.link }
            break
          case "started":
            next = {
              ...next,
              timeoutSecs: event.timeout_secs,
              startedAt: Date.now(),
              searchedFor: event.query,
              ...(event.corrected_from && !next.correctedFrom
                ? { correctedFrom: event.corrected_from, correctedTo: event.query }
                : {}),
            }
            break
          case "candidates":
            added.push(...event.items)
            next = { ...next, peers: next.peers + 1 }
            break
          case "finished":
            next = { ...next, status: "done", peers: event.peers }
            break
          case "failed":
            next = {
              ...next,
              status: "failed",
              error: serverLine(event.error.code, event.error.message),
              errorCode: event.error.code,
            }
            break
        }
      }
      return added.length ? { ...next, candidates: next.candidates.concat(added) } : next
    }
  }
}

/**
 * One search at a time, kept outside the page: going into an album, an artist or a
 * copy and coming back finds the results (and a search still running) as they
 * were, instead of asking Soulseek again (Apple Music keeps a tab's stack the
 * same way). A new query replaces it; a finished one is kept for 15 minutes.
 */
type Session = {
  key: string
  state: SearchState
  controller: AbortController
  endedAt: number | null
}

const KEEP_MS = 15 * 60 * 1000
let current: Session | null = null
const listeners = new Set<() => void>()
const notify = () => {
  for (const listener of listeners) listener()
}
const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}
const placeholders = new Map<string, SearchState>()

const keyOf = (query: string | null, exact: boolean) => (query ? `${exact ? 1 : 0}\u0000${query}` : "")

function reusable(session: Session | null, key: string): session is Session {
  if (!session || session.key !== key || session.state.status === "failed") return false
  return session.endedAt === null || Date.now() - session.endedAt < KEEP_MS
}

/** What the page shows for `key` right now: the kept search, or a fresh one starting. */
function snapshot(key: string): SearchState {
  if (!key) return initial
  if (current?.key === key) return current.state
  let placeholder = placeholders.get(key)
  if (!placeholder) {
    placeholders.clear()
    placeholder = reducer(initial, { type: "reset", query: key.slice(2) })
    placeholders.set(key, placeholder)
  }
  return placeholder
}

function start(query: string, exact: boolean, key: string): Session {
  current?.controller.abort()
  const session: Session = {
    key,
    state: reducer(initial, { type: "reset", query }),
    controller: new AbortController(),
    endedAt: null,
  }
  current = session
  const dispatch = (action: Action) => {
    session.state = reducer(session.state, action)
    if (session.state.status !== "running") session.endedAt ??= Date.now()
    if (session === current) notify()
  }
  let pending: SearchEvent[] = []
  const flush = () => {
    if (pending.length) {
      const events = pending
      pending = []
      dispatch({ type: "events", events })
    }
  }
  const timer = window.setInterval(flush, 180)
  const signal = session.controller.signal
  signal.addEventListener("abort", () => window.clearInterval(timer))
  ;(async () => {
    try {
      const res = await fetch(`/api/v1/search?q=${encodeURIComponent(query)}${exact ? "&exact=true" : ""}`, {
        signal,
        headers: { accept: "text/event-stream" },
      })
      if (!res.ok) {
        const error = await toApiError(res)
        dispatch({ type: "error", message: error.message, code: error.code })
        return
      }
      await readEventStream(res, (data) => pending.push(JSON.parse(data) as SearchEvent), signal)
      flush()
    } catch (err) {
      if (signal.aborted) return
      flush()
      dispatch({ type: "error", code: "network", message: OFFLINE_LINE })
      console.error(err)
    } finally {
      window.clearInterval(timer)
    }
  })()
  return session
}


/** Only for tests: forget the kept search. */
export function resetSearches() {
  current?.controller.abort()
  current = null
  placeholders.clear()
}

/**
 * Run a Soulseek search for `query` and stream results into state. Changing or
 * clearing the query cancels the previous search; leaving the page doesn't, so
 * back finds it again. Updates are batched so a burst of peer responses
 * re-renders a few times per second, not once per peer. `exact` searches for the
 * words as typed, without fixing typos.
 */
export function useSearch(query: string | null, exact = false): SearchState {
  const key = keyOf(query, exact)
  useEffect(() => {
    if (!query) {
      // Cleared on purpose (the page is still here): stop asking Soulseek.
      current?.controller.abort()
      current = null
      notify()
      return
    }
    if (!reusable(current, key)) {
      start(query, exact, key)
      notify()
    }
  }, [query, exact, key])
  return useSyncExternalStore(subscribe, () => snapshot(key))
}

/** Try again after a failed search: ask Soulseek afresh, even for the same words. */
export function searchAgain(query: string, exact = false) {
  start(query, exact, keyOf(query, exact))
  notify()
}
