import {
  type InvalidateQueryFilters,
  type QueryClient,
  type QueryKey,
  type UseMutationOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query"
import { useCallback, useMemo, useState } from "react"

import { ApiError, errorText } from "@/lib/api"

/**
 * Actions that start something (a hunt, a wishlist item, a follow) show as started the moment
 * they're tapped, and the server's own row takes over once it answers. If it says no, the item
 * turns into a failure that says why, and stays until it's dismissed or started again.
 *
 * Placeholders live next to the list, under `["started", ...queryKey]`, not in it: a refetch or a
 * cancelled fetch would otherwise wipe them. The list's own hook lays them over the server's data
 * with `useWithStarts`, so every screen reading the list sees them without changing.
 */

/** One action between the tap and the server's answer, or one that failed. */
export type Start<D> = {
  id: number
  /** The same thing started again replaces an earlier failure. */
  key: string
  /** What was started, in a few words, for a failure line. */
  label: string | null
  state: "starting" | "failed"
  /** Why it failed, in plain words. */
  reason: string | null
  /** Unix milliseconds. */
  at: number
  /** The list with it started. Leaves the list alone once the server's data has the real thing. */
  show: (data: D | undefined) => D | undefined
}

export type OptimisticStart<V, R, D> = {
  /** The list it shows in. */
  queryKey: QueryKey
  start: (vars: V) => Promise<R>
  /** How the list looks while it starts. Worked out at the tap, so it may read other caches. */
  show: (vars: V, client: QueryClient) => (data: D | undefined) => D | undefined
  label?: (vars: V) => string | null
  /** Which earlier failure starting this replaces. Defaults to the variables as JSON. */
  key?: (vars: V) => string
  /** A reply that's a success but still says no (a future server's failed state), as its reason. */
  failed?: (result: R) => string | null | undefined
  /** Other lists that change with it. */
  alsoRefresh?: InvalidateQueryFilters[]
  onSuccess?: (result: R, vars: V) => void
  /** The screen shows the failure itself, so skip the toast. */
  quiet?: boolean
}

const EMPTY: never[] = []
const placeholders = new WeakSet<object>()

export const startsKey = (queryKey: QueryKey): QueryKey => ["started", ...queryKey]

/** The key a start gets when its options don't say: its variables as JSON. */
export const startKey = (vars: unknown): string => JSON.stringify(vars) ?? ""

/** Mark an item as a placeholder, so a screen can show it as starting. */
export function markStarting<T extends object>(item: T): T {
  placeholders.add(item)
  return item
}

/** Whether an item is a placeholder for something still starting. */
export const isStarting = (item: object | null | undefined): boolean => !!item && placeholders.has(item)

/** Why something failed, in plain words: the server's own reason when it gives one. */
export function reasonOf(error: unknown): string {
  const reason = (error as { reason?: unknown } | null)?.reason
  return typeof reason === "string" && reason.trim() ? reason.trim() : errorText(error)
}

export const readStarts = <D>(client: QueryClient, queryKey: QueryKey): Start<D>[] =>
  client.getQueryData<Start<D>[]>(startsKey(queryKey)) ?? EMPTY

function writeStarts<D>(client: QueryClient, queryKey: QueryKey, change: (starts: Start<D>[]) => Start<D>[]) {
  client.setQueryData<Start<D>[]>(startsKey(queryKey), (starts = EMPTY) => change(starts))
}

export function dismissStart(client: QueryClient, queryKey: QueryKey, id: number) {
  writeStarts(client, queryKey, (starts) => starts.filter((s) => s.id !== id))
}

/** The server's data with everything still starting laid over it, oldest first. */
export function withStarts<D>(data: D | undefined, starts: Start<D>[]): D | undefined {
  return starts.reduce((shown, s) => (s.state === "starting" ? s.show(shown) : shown), data)
}

let nextId = 1

/**
 * The parts of an optimistic start, without React: `begin` puts the placeholder in at once, and
 * the mutation options settle it. `useOptimisticStart` is the hook; tests drive this directly.
 */
export function optimisticStart<V, R, D>(
  client: QueryClient,
  opts: OptimisticStart<V, R, D>,
  /** Placeholders begun but not yet picked up by their mutation, in order. */
  queue: number[] = [],
) {
  const refresh = () =>
    Promise.allSettled(
      [{ queryKey: opts.queryKey }, ...(opts.alsoRefresh ?? [])].map((filters) => client.invalidateQueries(filters)),
    )

  const begin = (vars: V): number => {
    const id = nextId++
    const key = opts.key?.(vars) ?? startKey(vars)
    const start: Start<D> = {
      id,
      key,
      label: opts.label?.(vars) ?? null,
      state: "starting",
      reason: null,
      at: Date.now(),
      show: opts.show(vars, client),
    }
    writeStarts<D>(client, opts.queryKey, (starts) => [
      ...starts.filter((s) => !(s.state === "failed" && s.key === key)),
      start,
    ])
    queue.push(id)
    return id
  }

  const options: UseMutationOptions<R, Error, V, { id: number }> = {
    meta: { quiet: !!opts.quiet },
    mutationFn: async (vars) => {
      const result = await opts.start(vars)
      const no = opts.failed?.(result)
      if (no) throw Object.assign(new ApiError(200, "failed", no), { reason: no })
      return result
    },
    // Begun by `begin` at the tap; a mutation run some other way begins here.
    onMutate: (vars) => ({ id: queue.shift() ?? begin(vars) }),
    onSuccess: (result, vars, context) => {
      opts.onSuccess?.(result, vars)
      // The placeholder leaves once the list has the real thing, so nothing blinks.
      void refresh().finally(() => dismissStart(client, opts.queryKey, context.id))
    },
    onError: (error, _vars, context) => {
      if (context) {
        const reason = reasonOf(error)
        writeStarts<D>(client, opts.queryKey, (starts) =>
          starts.map((s) => (s.id === context.id ? { ...s, state: "failed", reason } : s)),
        )
      }
      // Anything changed in place goes back to what the server says.
      void refresh()
    },
  }
  return { begin, options }
}

/**
 * A mutation that shows as started straight away. `mutate` puts the placeholder in before it
 * returns; a failure keeps it, as a failure with a reason (`useStarts`), and toasts why.
 */
export function useOptimisticStart<V, R, D>(opts: OptimisticStart<V, R, D>) {
  const client = useQueryClient()
  // Kept for the hook's life: `begin` and the mutation it starts hand placeholders over through it.
  const [queue] = useState<number[]>(() => [])
  const { begin, options } = optimisticStart(client, opts, queue)
  const mutation = useMutation(options)
  const mutate: typeof mutation.mutate = (...args) => {
    begin(args[0] as V)
    mutation.mutate(...args)
  }
  const mutateAsync: typeof mutation.mutateAsync = (...args) => {
    begin(args[0] as V)
    return mutation.mutateAsync(...args)
  }
  return { ...mutation, mutate, mutateAsync }
}

/** Everything started on a list that the server hasn't taken over yet, and the failures. */
export function useStarts<D>(queryKey: QueryKey) {
  const client = useQueryClient()
  const key = startsKey(queryKey)
  const { data = EMPTY } = useQuery({
    queryKey: key,
    queryFn: () => readStarts<D>(client, queryKey),
    initialData: () => readStarts<D>(client, queryKey),
    staleTime: Infinity,
    gcTime: Infinity,
  })
  const starting = useMemo(() => data.filter((s) => s.state === "starting"), [data])
  const failed = useMemo(() => data.filter((s) => s.state === "failed"), [data])
  const dismiss = (id: number) => dismissStart(client, queryKey, id)
  return { all: data as Start<D>[], starting, failed, dismiss }
}

/** A `select` for the list's own query that lays what's starting over the server's data. */
export function useWithStarts<D>(queryKey: QueryKey): (data: D) => D {
  const { all } = useStarts<D>(queryKey)
  return useCallback((data: D) => withStarts(data, all) ?? data, [all])
}

/** The latest start with one of these keys: a retry replaces an earlier failure, so newest wins. */
export function startOf<D>(starts: Start<D>[], ...keys: string[]): Start<D> | undefined {
  for (let i = starts.length - 1; i >= 0; i--) if (keys.includes(starts[i].key)) return starts[i]
  return undefined
}

/**
 * Where one thing's start is, for the row that shows it: on its way, or why it didn't go.
 * `keys` are the starts' keys (`startKey(vars)` unless the options set their own).
 */
export function useStartOf(queryKey: QueryKey, ...keys: string[]) {
  const { all, dismiss } = useStarts(queryKey)
  const start = startOf(all, ...keys)
  return {
    starting: start?.state === "starting",
    reason: start?.state === "failed" ? (start.reason ?? "Didn't start.") : null,
    dismiss: () => start && dismiss(start.id),
  }
}
