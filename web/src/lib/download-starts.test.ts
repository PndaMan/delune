import { afterEach, describe, expect, test } from "bun:test"
import { MutationObserver, type QueryKey, QueryClient, QueryObserver } from "@tanstack/react-query"

import type { Candidate, DownloadJob, Me } from "@/lib/api"
import {
  anotherSourceOptions,
  bulkDownloadsOptions,
  describeJob,
  placeholderJob,
  startDownloadOptions,
} from "@/lib/downloads"
import { fetchWithCommandOptions } from "@/lib/external"
import { isStarting, type OptimisticStart, optimisticStart, readStarts, withStarts } from "@/lib/optimistic"
import { createRequestOptions, decideRequestOptions, type MusicRequest } from "@/lib/requests"

/** A promise settled from outside, like a server that answers when told to. */
function later<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((res) => (resolve = res))
  return { promise, resolve }
}

const settle = () => new Promise((r) => setTimeout(r, 10))

const realFetch = globalThis.fetch
afterEach(() => {
  globalThis.fetch = realFetch
})

/** Every request answers with what `answer` gives, once it's ready. */
function serve(answer: () => Promise<Response>) {
  globalThis.fetch = (() => answer()) as unknown as typeof fetch
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } })

/** The real hook's options, run against a list on screen, without React. */
function setup<V, R, D>(opts: OptimisticStart<V, R, D>, server: D) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const key: QueryKey = opts.queryKey
  const list = new QueryObserver(client, { queryKey: key, queryFn: async () => server })
  const unsubscribe = list.subscribe(() => {})
  const { begin, options } = optimisticStart<V, R, D>(client, opts)
  const mutation = new MutationObserver(client, options)
  const run = (vars: V) => {
    begin(vars)
    return mutation.mutate(vars).catch(() => {})
  }
  const shown = () => withStarts(client.getQueryData<D>(key), readStarts<D>(client, key))
  return { client, run, shown, starts: () => readStarts<D>(client, key), unsubscribe }
}

const me: Pick<Me, "username" | "permissions"> = {
  username: "sam",
  permissions: { delete: false } as Me["permissions"],
}

const candidate = {
  id: "c1",
  username: "alex",
  folder: "Music\\Album",
  title: "Album",
  parent: "Artist",
  files: [
    { path: "Music\\Album\\01.flac", size: 100 },
    { path: "Music\\Album\\cover.jpg", size: 10 },
  ],
} as unknown as Candidate

const job = (over: Partial<DownloadJob>): DownloadJob => ({
  ...placeholderJob({ username: "alex", folder: "x", title: "x", parent: null, files: [] }, "sam", "x"),
  ...over,
})

describe("downloads start straight away", () => {
  test("Download shows a starting job before the server answers", async () => {
    const answer = later<Response>()
    serve(() => answer.promise)
    const t = setup(startDownloadOptions(me), [] as DownloadJob[])
    await settle()
    void t.run({ candidate })
    const [shown] = t.shown() ?? []
    expect(shown).toMatchObject({ username: "alex", folder: "Music\\Album", status: "queued", total_bytes: 110 })
    expect(shown.files.map((f) => f.name)).toEqual(["01.flac", "cover.jpg"])
    expect(isStarting(shown)).toBe(true)
    expect(describeJob(shown)).toBe("Starting")
    answer.resolve(json(job({ id: "j1" })))
    t.unsubscribe()
  })

  test("a refused Download leaves the list and keeps why", async () => {
    serve(async () => json({ code: "soulseek-offline", message: "Soulseek is offline." }, 503))
    const t = setup(startDownloadOptions(me), [] as DownloadJob[])
    await settle()
    await t.run({ candidate })
    await settle()
    expect(t.shown()).toEqual([])
    expect(t.starts()).toMatchObject([{ state: "failed", label: "Album" }])
    expect(t.starts()[0].reason).toBeTruthy()
    t.unsubscribe()
  })

  test("the same folder already going gets no second row", async () => {
    serve(() => new Promise(() => {}))
    const going = job({ id: "j1", username: "alex", folder: "Music\\Album", status: "downloading" })
    const t = setup(startDownloadOptions(me), [going])
    await settle()
    void t.run({ candidate })
    expect(t.shown()?.map((j) => j.id)).toEqual(["j1"])
    t.unsubscribe()
  })

  test("someone else's copy starts in the stopped job's place", async () => {
    serve(() => new Promise(() => {}))
    const stopped = job({ id: "j1", status: "failed", error: "Gone" })
    const other = job({ id: "j2", status: "imported" })
    const t = setup(anotherSourceOptions(), [stopped, other])
    await settle()
    void t.run("j1")
    const shown = t.shown() ?? []
    expect(shown.map((j) => j.id)).toEqual(["starting:another:j1", "j2"])
    expect(describeJob(shown[0])).toBe("Starting")
    t.unsubscribe()
  })

  test("a fetched link shows in Downloads at once", async () => {
    serve(() => new Promise(() => {}))
    const t = setup(fetchWithCommandOptions(me), [] as DownloadJob[])
    await settle()
    void t.run({ url: "https://soundcloud.com/a/b", title: "B", artist: "A" })
    expect(t.shown()).toMatchObject([{ title: "B", folder: "https://soundcloud.com/a/b" }])
    t.unsubscribe()
  })

  test("clearing and pausing only touch what this person may", async () => {
    serve(() => new Promise(() => {}))
    const mine = { requested_by: "sam" }
    const jobs = [
      job({ id: "done", status: "imported", ...mine }),
      job({ id: "theirs", status: "imported", requested_by: "kim" }),
      job({ id: "failed", status: "failed", ...mine }),
      job({ id: "running", status: "downloading", ...mine }),
    ]
    const t = setup(bulkDownloadsOptions(me), jobs)
    await settle()
    void t.run("clear-finished")
    expect(t.shown()?.map((j) => j.id)).toEqual(["theirs", "failed", "running"])
    void t.run("pause-all")
    const running = t.shown()?.find((j) => j.id === "running")
    expect(running?.status).toBe("cancelled")
    expect(isStarting(running)).toBe(true)
    t.unsubscribe()
  })
})

const request = (over: Partial<MusicRequest>): MusicRequest => ({
  id: "r1",
  requested_by: "sam",
  requested_at: 0,
  title: "Album",
  artist: "Artist",
  query: "Artist Album",
  link: null,
  download: null,
  quality_label: null,
  note: null,
  status: "pending",
  decided_by: null,
  decided_at: null,
  reason: null,
  download_id: null,
  wishlist_id: null,
  cover: null,
  ...over,
})

describe("requests start straight away", () => {
  const ask = {
    title: "Album",
    artist: "Artist",
    query: "Artist Album",
    link: null,
    download: null,
    quality_label: null,
    note: null,
    cover: null,
  }

  test("a request shows as waiting for approval at once", async () => {
    serve(() => new Promise(() => {}))
    const t = setup(createRequestOptions(me), [] as MusicRequest[])
    await settle()
    void t.run(ask)
    const [shown] = t.shown() ?? []
    expect(shown).toMatchObject({ title: "Album", status: "pending", requested_by: "sam" })
    expect(isStarting(shown)).toBe(true)
    t.unsubscribe()
  })

  test("asking again for something open adds nothing", async () => {
    serve(() => new Promise(() => {}))
    const t = setup(createRequestOptions(me), [request({ query: "artist album", status: "searching" })])
    await settle()
    void t.run(ask)
    expect(t.shown()?.map((r) => r.id)).toEqual(["r1"])
    t.unsubscribe()
  })

  test("approve and decline show at once, and a refusal puts it back", async () => {
    serve(async () => json({ code: "forbidden", message: "Only people who approve can." }, 403))
    const t = setup(decideRequestOptions(me), [
      request({}),
      request({ id: "r2", download: { username: "a", folder: "f", title: "t", parent: null, files: [] } }),
    ])
    await settle()
    void t.run({ id: "r1", approve: false, reason: "Not now" })
    void t.run({ id: "r2", approve: true })
    expect(t.shown()).toMatchObject([
      { id: "r1", status: "declined", reason: "Not now", decided_by: "sam" },
      { id: "r2", status: "downloading" },
    ])
    await settle()
    expect(t.shown()?.map((r) => r.status)).toEqual(["pending", "pending"])
    expect(t.starts().map((s) => s.state)).toEqual(["failed", "failed"])
    t.unsubscribe()
  })
})
