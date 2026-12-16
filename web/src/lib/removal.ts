import { type QueryKey, useMutation, useQueryClient } from "@tanstack/react-query"

import { ApiError } from "@/lib/api"

/**
 * Every delete works the same way: the row goes at once, comes back if the server says no (the
 * mutation cache's toast says why), and the list is fetched again either way. A 404 means it was
 * already gone, which is what was wanted.
 */
export function useRemoval<V, T = unknown>({
  queryKey,
  remove,
  drop,
  alsoRefresh = [],
}: {
  /** The list the item is in. */
  queryKey: QueryKey
  remove: (vars: V) => Promise<unknown>
  /** The list without the item. */
  drop: (data: T, vars: V) => T
  /** Other lists that change with it. */
  alsoRefresh?: QueryKey[]
}) {
  const client = useQueryClient()
  return useMutation({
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
    onError: (_error, _vars, context) => {
      if (context?.before !== undefined) client.setQueryData(queryKey, context.before)
    },
    onSettled: () => {
      for (const key of [queryKey, ...alsoRefresh]) void client.invalidateQueries({ queryKey: key })
    },
  })
}

/** A list without the item that has this id. */
export const withoutId =
  <T extends { id: string | number }>() =>
  (items: T[], id: T["id"]): T[] =>
    items.filter((item) => item.id !== id)

/** What a download's delete asks (the iOS app asks the same). */
export const DELETE_DOWNLOAD = "Delete this download and its files?"
