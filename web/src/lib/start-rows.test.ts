import { afterEach, describe, expect, test } from "bun:test"
import { MutationObserver, QueryClient, QueryObserver } from "@tanstack/react-query"

import type { DownloadJob, Me } from "@/lib/api"
import type { Hunt, HuntRequest } from "@/lib/api.generated"
import { anotherSourceOptions, placeholderJob } from "@/lib/downloads"
import { withHunt, withHunts } from "@/lib/hunt-starts"
import { huntFor } from "@/lib/hunt-view"
import {
  type OptimisticStart,
  optimisticStart,
  readStarts,
  type Start,
  startKey,
  startOf,
  withStarts,
} from "@/lib/optimistic"
import { decideRequestOptions, type MusicRequest } from "@/lib/requests"

// The rows that read one start each (hunts, requests, downloads, upgrades, radar) find it by key.

const settle = () => new Promise((r) => setTimeout(r, 10))

const realFetch = globalThis.fetch
afterEach(() => {
  globalThis.fetch = realFetch
})

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } })

function serve(answer: () => Promise<Response>) {
  globalThis.fetch = (() => answer()) as unknown as typeof fetch
}

function setup<V, R, D>(opts: OptimisticStart<V, R, D>, server: D) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const list = new QueryObserver(client, { queryKey: opts.queryKey, queryFn: async () => server })
  const unsubscribe = list.subscribe(() => {})
  const { begin, options } = optimisticStart<V, R, D>(client, opts)
  const mutation = new MutationObserver(client, options)
  const run = (vars: V) => {
    begin(vars)
    return mutation.mutate(vars).catch(() => {})
  }
  const starts = () => readStarts<D>(client, opts.queryKey)
  const shown = () => withStarts(client.getQueryData<D>(opts.queryKey), starts())
  return { run, starts, shown, unsubscribe }
}

const start = (over: Partial<Start<unknown>>): Start<unknown> => ({
  id: 1,
  key: "k",
  label: null,
  state: "starting",
  reason: null,
  at: 0,
  show: (d) => d,
  ...over,
})

const me: Pick<Me, "username"> = { username: "sam" }

describe("a row finds its own start", () => {
  test("the newest start with the key wins, and other keys are left alone", () => {
    const starts = [
      start({ id: 1, key: "a", state: "failed", reason: "No" }),
      start({ id: 2, key: "b", state: "failed", reason: "Not this one" }),
      start({ id: 3, key: "a", state: "starting" }),
    ]
    expect(startOf(starts, "a")?.id).toBe(3)
    expect(startOf(starts, "x", "b")?.reason).toBe("Not this one")
    expect(startOf(starts, "x")).toBeUndefined()
  })

  test("a start without its own key is found by its variables", async () => {
    serve(async () => json({ code: "x", message: "Nope" }, 500))
    const t = setup<{ id: string; candidate_id: string }, unknown, unknown[]>(
      {
        queryKey: ["hunts"],
        start: async () => {
          const res = await fetch("/x")
          if (!res.ok) throw Object.assign(new Error("Nope"), { reason: "Nobody has it." })
        },
        show: () => (d) => d,
      },
      [],
    )
    await settle()
    void t.run({ id: "h1", candidate_id: "c1" })
    await settle()
    // The pick row builds the same variables, so it finds the failure.
    expect(startOf(t.starts(), startKey({ id: "h1", candidate_id: "c1" }))).toMatchObject({
      state: "failed",
      reason: "Nobody has it.",
    })
    expect(startOf(t.starts(), startKey({ id: "h1", candidate_id: "c2" }))).toBeUndefined()
    t.unsubscribe()
  })

  test("a refused decision is on the request's own id", async () => {
    serve(async () => json({ code: "forbidden", message: "Only people who approve can." }, 403))
    const pending = { id: "r1", requested_by: "jo", query: "a b", status: "pending" } as unknown as MusicRequest
    const t = setup(decideRequestOptions(me), [pending])
    await settle()
    void t.run({ id: "r1", approve: true })
    await settle()
    expect(startOf(t.starts(), "r1")?.state).toBe("failed")
    expect(startOf(t.starts(), "r1")?.reason).toBeTruthy()
    t.unsubscribe()
  })

  test("Try someone else is quiet, and its refusal sits on the stopped job", async () => {
    serve(async () => json({ code: "not-found", message: "Nobody else has it." }, 404))
    const stopped = {
      ...placeholderJob({ username: "alex", folder: "x", title: "x", parent: null, files: [] }, "sam", "j1"),
      status: "failed",
    } as DownloadJob
    const opts = anotherSourceOptions()
    expect(opts.quiet).toBe(true)
    const t = setup(opts, [stopped])
    await settle()
    void t.run("j1")
    await settle()
    // The placeholder is gone and the job is back, with why next to it.
    expect(t.shown()?.map((j) => j.id)).toEqual(["j1"])
    expect(startOf(t.starts(), startKey("j1"))).toMatchObject({ state: "failed", reason: "Nobody else has it." })
    t.unsubscribe()
  })
})

describe("hunts show where they're shown", () => {
  const request = (album: string): HuntRequest => ({ artist: "Artist", album }) as HuntRequest
  const hunt = (over: Partial<Hunt>) => ({ ...withHunts([request("x")], "sam")([])[0], ...over }) as Hunt

  test("an upgrade or a playlist's album reads as looking the moment it's tapped", () => {
    const shown = withHunts([request("Blue Lines")], "sam")([])
    expect(huntFor(shown, "artist", "blue lines")).toMatchObject({ status: "searching", id: "starting:Artist\u0000Blue Lines" })
  })

  test("a finished or stopped hunt doesn't count", () => {
    const hunts = [hunt({ id: "1", album: "A", status: "done" }), hunt({ id: "2", album: "A", status: "cancelled" })]
    expect(huntFor(hunts, "Artist", "A")).toBeUndefined()
  })

  test("Search again shows on the row at once", () => {
    const hunts = [hunt({ id: "h1", album: "A", status: "watching" })]
    expect(huntFor(withHunt("h1", () => ({ status: "searching" }))(hunts), "Artist", "A")?.status).toBe("searching")
  })
})
