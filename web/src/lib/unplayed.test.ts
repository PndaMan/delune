import { describe, expect, test } from "bun:test"
import { MutationObserver, QueryClient, QueryObserver } from "@tanstack/react-query"

import { ApiError } from "@/lib/api"
import type { UnplayedAlbum, UnplayedAlbums } from "@/lib/api.generated"
import { removalOptions } from "@/lib/removal"
import { UNPLAYED_KEY, type UnplayedApi, undoRemoval, unplayedRemoval } from "@/lib/unplayed"

const album = (id: string, bytes: number): UnplayedAlbum => ({
  id,
  folder: `Artist/${id}`,
  artist: "Artist",
  album: id,
  bytes,
  added_at: 1,
  cover: null,
  owner: "sam",
})

const settle = () => new Promise((r) => setTimeout(r, 10))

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

function setup(api: UnplayedApi) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  let server: UnplayedAlbums = { albums: [album("big", 300), album("small", 100)], measured_at: 1 }
  const list = new QueryObserver(client, { queryKey: UNPLAYED_KEY, queryFn: async () => server })
  list.subscribe(() => {})
  const removed: [string, string][] = []
  const mutation = new MutationObserver(
    client,
    removalOptions(
      client,
      unplayedRemoval(api, (a, batch) => removed.push([a.id, batch])),
    ),
  )
  const shown = () => client.getQueryData<UnplayedAlbums>(UNPLAYED_KEY)?.albums.map((a) => a.id)
  return { client, mutation, shown, removed, setServer: (data: UnplayedAlbums) => (server = data) }
}

describe("removing an album nobody plays", () => {
  test("the row goes before the server answers, and Undo brings it back in size order", async () => {
    const answer = later<{ batch: string }>()
    const undone: string[] = []
    const api: UnplayedApi = {
      remove: () => answer.promise,
      undo: async () => ({ left: [] }),
    }
    const t = setup(api)
    await settle()
    const done = t.mutation.mutate(album("big", 300))
    await settle()
    expect(t.shown()).toEqual(["small"])
    t.setServer({ albums: [album("small", 100)], measured_at: 2 })
    answer.resolve({ batch: "b1" })
    await done
    await settle()
    expect(t.removed).toEqual([["big", "b1"]])
    expect(t.shown()).toEqual(["small"])

    t.setServer({ albums: [album("big", 300), album("small", 100)], measured_at: 3 })
    const back = later<{ left: string[] }>()
    const slow: UnplayedApi = {
      ...api,
      undo: (batch) => {
        undone.push(batch)
        return back.promise
      },
    }
    const undo = undoRemoval(t.client, album("big", 300), "b1", slow)
    await settle()
    // Back before the server answers.
    expect(t.shown()).toEqual(["big", "small"])
    back.resolve({ left: [] })
    await undo
    expect(undone).toEqual(["b1"])
  })

  test("a refusal puts the row back; already gone counts as done", async () => {
    let answer: unknown = new ApiError(409, "remove-failed", "That didn't work, and nothing changed.")
    const api: UnplayedApi = {
      remove: async () => {
        throw answer
      },
      undo: async () => ({ left: [] }),
    }
    const t = setup(api)
    await settle()
    await t.mutation.mutate(album("big", 300)).catch(() => {})
    await settle()
    expect(t.shown()).toEqual(["big", "small"])
    expect(t.mutation.getCurrentResult().error?.message).toBe("That didn't work, and nothing changed.")

    answer = new ApiError(404, "not-found", "That album isn't there any more.")
    t.setServer({ albums: [album("small", 100)], measured_at: 2 })
    await t.mutation.mutate(album("big", 300))
    await settle()
    expect(t.shown()).toEqual(["small"])
  })

  test("a failed undo takes the row out again and says why", async () => {
    const api: UnplayedApi = {
      remove: async () => ({ batch: "b1" }),
      undo: async () => {
        throw new ApiError(404, "not-found", "There's nothing of yours to put back.")
      },
    }
    const t = setup(api)
    await settle()
    t.setServer({ albums: [album("small", 100)], measured_at: 2 })
    await t.mutation.mutate(album("big", 300))
    await settle()
    const reasons: string[] = []
    await undoRemoval(t.client, album("big", 300), "b1", api, (reason) => reasons.push(reason))
    expect(t.shown()).toEqual(["small"])
    expect(reasons).toEqual(["There's nothing of yours to put back."])
  })
})
