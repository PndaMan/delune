import { describe, expect, test } from "bun:test"

import { albumParams, checkedText, checkPhase, pollWhileChecking, progressText } from "@/lib/library-checks"

describe("checkPhase", () => {
  test("a first check that's running says how far it has got", () => {
    const phase = checkPhase({ checking: true, checked_at: null, progress: { done: 1200, total: 5000 } })
    expect(phase).toEqual({ kind: "checking", progress: { done: 1200, total: 5000 } })
    expect(progressText({ done: 1200, total: 5000 })).toBe(`${(1200).toLocaleString()} of ${(5000).toLocaleString()}`)
  })

  test("a failed first check says why instead of loading forever", () => {
    expect(checkPhase({ checking: false, checked_at: null, error: "Can't read the music folder." })).toEqual({
      kind: "failed",
      reason: "Can't read the music folder.",
    })
  })

  test("a failed later check keeps the last results and says why", () => {
    expect(checkPhase({ checking: false, checked_at: 10, error: "The check took too long." })).toEqual({
      kind: "ready",
      failed: "The check took too long.",
    })
    expect(checkPhase({ checking: true, checked_at: 10 })).toEqual({ kind: "ready", failed: null })
  })

  test("it asks again only while the server is checking", () => {
    expect(pollWhileChecking({ state: { data: { checking: true, checked_at: null } } })).toBe(2000)
    expect(pollWhileChecking({ state: { data: { checking: false, checked_at: 1 } } })).toBe(false)
    expect(pollWhileChecking({ state: {} })).toBe(false)
  })
})

test("a list that's still filling says how far it has got", () => {
  expect(checkedText({ done: 312, total: 1500 })).toBe(`${(312).toLocaleString()} of ${(1500).toLocaleString()} checked`)
  expect(checkedText(null)).toBeNull()
  expect(checkedText(undefined)).toBeNull()
})

describe("albumParams", () => {
  test("a row opens its album by artist and title", () => {
    expect(albumParams("Radiohead", "Kid A")).toEqual({ artist: "Radiohead", title: "Kid A" })
  })

  test("a row with no artist still opens", () => {
    expect(albumParams("  ", "Untitled")).toEqual({ artist: "-", title: "Untitled" })
    expect(albumParams(null, "Untitled")).toEqual({ artist: "-", title: "Untitled" })
  })
})
