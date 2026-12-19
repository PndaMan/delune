import { describe, expect, test } from "bun:test"
import { MutationObserver, QueryClient, QueryObserver } from "@tanstack/react-query"

import { ApiError } from "@/lib/api"
import {
  isStarting,
  markStarting,
  type OptimisticStart,
  optimisticStart,
  readStarts,
  withStarts,
} from "@/lib/optimistic"

type Row = { id: string; name: string }
const KEY = ["things"]

/** A promise settled from outside, like a server that answers when told to. */
function later<T>() {
  let resolve!: (value: T) => void
  let reject!: (error: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const settle = () => new Promise((r) => setTimeout(r, 10))

function setup(start: (name: string) => Promise<Row>, extra: Partial<OptimisticStart<string, Row, Row[]>> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  let server: Row[] = [{ id: "1", name: "old" }]
  // The list on screen: an observer keeps it active, so an invalidate refetches it.
  const list = new QueryObserver(client, { queryKey: KEY, queryFn: async () => server })
  const unsubscribe = list.subscribe(() => {})
  const { begin, options } = optimisticStart<string, Row, Row[]>(client, {
    queryKey: KEY,
    start,
    show: (name) => (rows: Row[] = []) => [{ id: `starting:${name}`, name }, ...rows],
    label: (name) => name,
    ...extra,
  })
  const mutation = new MutationObserver(client, options)
  const run = (name: string) => {
    begin(name)
    return mutation.mutate(name).catch(() => {})
  }
  const shown = () => withStarts(client.getQueryData<Row[]>(KEY), readStarts<Row[]>(client, KEY))
  return { client, run, shown, setServer: (rows: Row[]) => (server = rows), unsubscribe }
}

describe("useOptimisticStart", () => {
  test("the placeholder is there before the server answers", async () => {
    const answer = later<Row>()
    const t = setup(() => answer.promise)
    await settle()
    void t.run("new")
    // Nothing awaited: it shows the moment it's tapped.
    expect(t.shown()?.map((r) => r.name)).toEqual(["new", "old"])
    expect(readStarts(t.client, KEY)).toMatchObject([{ state: "starting", label: "new", reason: null }])
    answer.resolve({ id: "2", name: "new" })
    t.unsubscribe()
  })

  test("a failure stays, with the server's reason", async () => {
    const t = setup(() => Promise.reject(new ApiError(503, "soulseek_offline", "Soulseek is offline.")))
    await settle()
    await t.run("new")
    await settle()
    expect(readStarts(t.client, KEY)).toMatchObject([{ state: "failed", label: "new", reason: "Soulseek is offline." }])
    // The list goes back to the server's, without the placeholder.
    expect(t.shown()?.map((r) => r.name)).toEqual(["old"])
    t.unsubscribe()
  })

  test("a reason field on the error wins over its message", async () => {
    const t = setup(() => Promise.reject(Object.assign(new Error("Bad"), { reason: "No copy anywhere" })))
    await t.run("new")
    expect(readStarts(t.client, KEY)[0]).toMatchObject({ state: "failed", reason: "No copy anywhere" })
    t.unsubscribe()
  })

  test("a success reply that still says no is a failure", async () => {
    const t = setup(async () => ({ id: "2", name: "new" }), { failed: () => "Couldn't find the album" })
    await t.run("new")
    expect(readStarts(t.client, KEY)[0]).toMatchObject({ state: "failed", reason: "Couldn't find the album" })
    t.unsubscribe()
  })

  test("starting it again replaces the failure", async () => {
    let fail = true
    const answer = later<Row>()
    const t = setup(() => (fail ? Promise.reject(new ApiError(500, "x", "Nope.")) : answer.promise))
    await t.run("new")
    fail = false
    void t.run("new")
    expect(readStarts(t.client, KEY)).toMatchObject([{ state: "starting" }])
    answer.resolve({ id: "2", name: "new" })
    t.unsubscribe()
  })

  test("on success the refetched list takes over", async () => {
    const answer = later<Row>()
    const t = setup(() => answer.promise)
    await settle()
    void t.run("new")
    t.setServer([
      { id: "2", name: "new" },
      { id: "1", name: "old" },
    ])
    answer.resolve({ id: "2", name: "new" })
    await settle()
    expect(readStarts(t.client, KEY)).toEqual([])
    expect(t.shown()).toEqual([
      { id: "2", name: "new" },
      { id: "1", name: "old" },
    ])
    t.unsubscribe()
  })

  test("placeholders can be told apart", () => {
    expect(isStarting(markStarting({ id: "x" }))).toBe(true)
    expect(isStarting({ id: "x" })).toBe(false)
  })
})
