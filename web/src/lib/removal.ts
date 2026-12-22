import { hashKey, type QueryClient, type QueryKey, useMutation, useQueryClient } from "@tanstack/react-query"
import { useCallback, useEffect, useRef } from "react"

import { ApiError, errorText } from "@/lib/api"
import { toast, undoable } from "@/lib/toast"

export type Removal<V, T> = {
  /** The list the item is in. */
  queryKey: QueryKey
  remove: (vars: V) => Promise<unknown>
  /** The list without the item. */
  drop: (data: T, vars: V) => T
  /** Other lists that change with it. */
  alsoRefresh?: QueryKey[]
}

/** `useRemoval`'s mutation, for a `MutationObserver` outside React (tests). */
export function removalOptions<V, T = unknown>(
  client: QueryClient,
  { queryKey, remove, drop, alsoRefresh = [] }: Removal<V, T>,
) {
  return {
    mutationFn: async (vars: V) => {
      try {
        await remove(vars)
      } catch (error) {
        if (!(error instanceof ApiError && error.status === 404)) throw error
      }
    },
    onMutate: async (vars: V) => {
      await client.cancelQueries({ queryKey })
      const before = client.getQueryData<T>(queryKey)
      if (before !== undefined) client.setQueryData<T>(queryKey, drop(before, vars))
      return { before }
    },
    onError: (_error: unknown, _vars: V, context: { before: T | undefined } | undefined) => {
      if (context?.before !== undefined) client.setQueryData(queryKey, context.before)
    },
    onSettled: () => {
      for (const key of [queryKey, ...alsoRefresh]) void client.invalidateQueries({ queryKey: key })
    },
  }
}

/**
 * Every delete works the same way: the row goes at once, comes back if the server says no (the
 * mutation cache's toast says why), and the list is fetched again either way. A 404 means it was
 * already gone, which is what was wanted.
 */
export function useRemoval<V, T = unknown>(removal: Removal<V, T>) {
  const client = useQueryClient()
  return useMutation(removalOptions(client, removal))
}

/**
 * `undoableRemoval`: the row goes at once, a toast offers Undo for six seconds, and the server
 * hears about it when the toast goes (Mail). Refetches meanwhile can't bring the row back. A
 * failed delete puts it back and says why.
 */
export function undoableRemoval<V, T = unknown>(
  client: QueryClient,
  { queryKey, remove, drop, alsoRefresh = [] }: Removal<V, T>,
  vars: V,
  message = "Removed",
) {
  let before: T | undefined
  let unsubscribe = () => {}
  const refresh = () => {
    unsubscribe()
    for (const key of [queryKey, ...alsoRefresh]) void client.invalidateQueries({ queryKey: key })
  }
  undoable({
    message,
    apply: () => {
      void client.cancelQueries({ queryKey })
      before = client.getQueryData<T>(queryKey)
      if (before !== undefined) client.setQueryData<T>(queryKey, drop(before, vars))
      const hash = hashKey(queryKey)
      unsubscribe = client.getQueryCache().subscribe((event) => {
        if (event.type !== "updated" || event.action.type !== "success" || event.action.manual) return
        if (event.query.queryHash !== hash || event.query.state.data === undefined) return
        client.setQueryData<T>(queryKey, drop(event.query.state.data as T, vars))
      })
    },
    revert: () => {
      unsubscribe()
      if (before !== undefined) client.setQueryData<T>(queryKey, before)
      refresh()
    },
    commit: async () => {
      try {
        await remove(vars)
      } catch (error) {
        if (!(error instanceof ApiError && error.status === 404)) throw error
      }
      refresh()
    },
    onError: (error) => toast(errorText(error), "error"),
  })
}

/** `undoableRemoval` as a hook: `const remove = useUndoableRemoval(...); remove(id)`. */
export function useUndoableRemoval<V, T = unknown>(removal: Removal<V, T>, message?: string | ((vars: V) => string)) {
  const client = useQueryClient()
  // The removal is a fresh object each render; the latest one runs.
  const latest = useRef({ removal, message })
  useEffect(() => {
    latest.current = { removal, message }
  })
  return useCallback((vars: V) => {
    const { removal, message } = latest.current
    undoableRemoval(client, removal, vars, typeof message === "function" ? message(vars) : message)
  }, [client])
}

/** A list without the item that has this id. */
export const withoutId =
  <T extends { id: string | number }>() =>
  (items: T[], id: T["id"]): T[] =>
    items.filter((item) => item.id !== id)

/** What a download's delete asks (the iOS app asks the same). */
export const DELETE_DOWNLOAD = "Delete this download and its files?"
