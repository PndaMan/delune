import { type QueryKey, useMutation, useQueryClient } from "@tanstack/react-query"
import { useCallback, useRef, useState } from "react"

import { errorText } from "@/lib/api"

/**
 * Settings save as they change (docs/ui-rounds/round-9/area-c.md): the control shows the new value
 * at once, the server hears straight away, and success is silent (the control already says it). A
 * failure puts the old value back and leaves a line under the control with the reason and Try
 * again, which sends the same change once more. No "Saved" banner, no Save button.
 */
export type Autosave<V> = {
  save: (vars: V) => void
  pending: boolean
  /** Why the last change didn't stick, in plain words. */
  error: string | null
  /** Send the change that failed again. */
  retry: () => void
  /** When the last change landed (ms), for a field's quiet tick. */
  savedAt: number
}

export function useAutosave<V, R, D = unknown>({
  queryKey,
  save,
  optimistic,
  write = true,
  onSaved,
}: {
  /** The cache the setting lives in. */
  queryKey: QueryKey
  save: (vars: V) => Promise<R>
  /** The cached data with the change in it, shown before the server answers. */
  optimistic?: (data: D, vars: V) => D
  /** The server answers with the new data for `queryKey` (default); false refetches instead. */
  write?: boolean
  onSaved?: (result: R, vars: V) => void
}): Autosave<V> {
  const client = useQueryClient()
  const last = useRef<V | null>(null)
  const [savedAt, setSavedAt] = useState(0)
  const mutation = useMutation({
    meta: { quiet: true },
    mutationFn: save,
    onMutate: async (vars: V) => {
      last.current = vars
      if (!optimistic) return { before: undefined as D | undefined }
      await client.cancelQueries({ queryKey })
      const before = client.getQueryData<D>(queryKey)
      if (before !== undefined) client.setQueryData<D>(queryKey, optimistic(before, vars))
      return { before }
    },
    onError: (_error, _vars, context) => {
      if (context?.before !== undefined) client.setQueryData(queryKey, context.before)
      else void client.invalidateQueries({ queryKey })
    },
    onSuccess: (result, vars) => {
      if (write) client.setQueryData(queryKey, result)
      else void client.invalidateQueries({ queryKey })
      setSavedAt(Date.now())
      onSaved?.(result, vars)
    },
  })
  const { mutate } = mutation
  const retry = useCallback(() => {
    if (last.current !== null) mutate(last.current)
  }, [mutate])
  return {
    save: mutate,
    pending: mutation.isPending,
    error: mutation.isError ? errorText(mutation.error) : null,
    retry,
    savedAt,
  }
}
