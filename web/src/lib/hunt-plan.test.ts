import { describe, expect, test } from "bun:test"

import type { Hunt, HuntAttempt, HuntOption, HuntStatus } from "@/lib/api.generated"
import { type PlanViewer, huntPlan } from "@/lib/hunt-plan"
import { placeholderHunt } from "@/lib/hunt-starts"
import { huntRequest } from "@/lib/hunts"
import { plural } from "@/lib/format"
import { PRESETS } from "@/lib/roles"

// The same cases as iOS HuntSheetTests.swift.
const admin: PlanViewer = { permissions: PRESETS.admin, can_import: true, username: "sam", admin: true }
const listener: PlanViewer = { permissions: PRESETS.listener, can_import: false, username: "sam", admin: false }

const option = { candidate: { id: "c1", username: "lowtide" }, matched: 13, expected: 13, problems: [] } as unknown as HuntOption

function hunt(status: HuntStatus, options = 0, noFlac = false): Hunt {
  return {
    ...placeholderHunt(huntRequest({ artist: "Burial", album: "Untrue" }), "sam"),
    id: "h1",
    looking_up: false,
    status,
    no_flac: noFlac,
    options: Array.from({ length: options }, () => option),
  }
}

const attempt = (username: string, reason: string, external: string | null = null): HuntAttempt => ({
  username,
  folder: "",
  quality_label: "FLAC",
  job_id: `j-${username}`,
  outcome: "failed",
  reason,
  picked: false,
  started_at: 0,
  free: null,
  external,
})

/** The SpotiFLAC miss from Aidan's screenshot: three people offline, one who stopped sharing, then the downloader. */
function missed(): Hunt {
  const offline = (user: string) => `Gave up after 5 tries: couldn't connect to ${user}; they may be offline or behind a firewall`
  return {
    ...hunt("watching"),
    attempts: [
      attempt("anna", offline("anna")),
      attempt("bob", offline("bob")),
      attempt("carl", offline("carl")),
      attempt("dave", "dave declined: File not shared."),
      attempt("SpotiFLAC", "SpotiFLAC stopped (exit 1). Last line: No results", "SpotiFLAC"),
    ],
    message: "SpotiFLAC: No results",
    fallback_tried: true,
  }
}

const plan = (h: Hunt, me: PlanViewer = admin, fetchWith: string | null = "SpotiFLAC", refused?: string) =>
  huntPlan(h, me, fetchWith, refused)
const free = (source: "internet-archive" | "bandcamp"): Hunt => ({
  ...hunt("watching"),
  free_offer: { source, url: "https://archive.org/details/x", found_at: 0 },
})

describe("the one big button", () => {
  test("busy hunts have none", () => {
    for (const status of ["searching", "downloading", "checking"] as const) expect(plan(hunt(status)).primary.kind).toBe("none")
    expect(plan({ ...hunt("watching"), id: "starting:Burial\u0000Untrue" }).primary.kind).toBe("none")
  })

  test("copies to pick are the list, not a button", () => {
    const picks = plan(hunt("needs-pick", 2))
    expect(picks.primary.kind).toBe("none")
    expect(picks.status).toBe("Pick a copy")
  })

  test("review and free copies lead", () => {
    expect(plan(hunt("review")).primary.kind).toBe("review")
    expect(plan(free("internet-archive")).primary.kind).toBe("get-free")
    expect(plan(free("internet-archive")).menu).toContainEqual({ kind: "not-now" })
    expect(plan(free("bandcamp")).primary.kind).toBe("open-bandcamp")
  })

  test("Fetch leads until it misses, then Search again does", () => {
    const waiting = plan(hunt("watching"))
    expect(waiting.primary).toEqual({ kind: "fetch", name: "SpotiFLAC" })
    expect(waiting.menu).toEqual([{ kind: "search-again" }, { kind: "find-on-soulseek" }, { kind: "stop" }])

    const after = plan(missed())
    expect(after.primary.kind).toBe("search-again")
    expect(after.menu).toEqual([{ kind: "fetch-again", name: "SpotiFLAC" }, { kind: "find-on-soulseek" }, { kind: "stop" }])
  })

  test("without a downloader Search again leads, never in the menu too", () => {
    const waiting = plan(hunt("watching"), admin, null)
    expect(waiting.primary.kind).toBe("search-again")
    expect(waiting.menu).not.toContainEqual({ kind: "search-again" })
  })

  test("lossy only is one tap", () => {
    const lossy = plan(hunt("watching", 2, true))
    expect(lossy.primary.kind).toBe("get-lossy")
    expect(lossy.menu).not.toContainEqual({ kind: "get-lossy" })
    expect(lossy.menu).toContainEqual({ kind: "fetch", name: "SpotiFLAC" })
  })

  test("someone who may only ask gets no buttons the server would refuse", () => {
    const theirs = plan(hunt("needs-pick", 2), listener, null)
    expect(theirs.primary.kind).toBe("none")
    expect(theirs.menu).toEqual([{ kind: "stop" }])
    expect(theirs.status).toBe("Being looked at")
    expect(plan(missed(), listener, null).tried).toEqual([])
  })
})

describe("one status line, one reason line", () => {
  test("the miss says Not found once and why once", () => {
    const after = plan(missed())
    expect(after.status).toBe("Not found")
    expect(after.reason).toEqual({ text: "SpotiFLAC couldn't find it", failed: false })
  })

  test("the server's plain miss is the reason, as sent", () => {
    const h = { ...missed(), message: "SpotiFLAC couldn't find this album." }
    expect(plan(h).reason).toEqual({ text: "SpotiFLAC couldn't find this album", failed: false })
  })

  test("the copy count is never a line", () => {
    expect(plan({ ...hunt("watching"), message: "5 copies didn't work out" }).reason).toBeNull()
  })

  test("a refused tap is the reason in plain words", () => {
    const refusal = "It isn't on Deezer, so there's nothing to hand over."
    expect(plan({ ...hunt("watching"), message: refusal }, admin, "SpotiFLAC", refusal).reason).toEqual({
      text: "Not on Deezer",
      failed: true,
    })
  })
})

describe("tried copies", () => {
  test("group by reason", () => {
    const after = plan(missed())
    expect(after.triedCount).toBe(5)
    expect(after.tried).toEqual([
      { names: ["anna", "bob", "carl"], why: "offline" },
      { names: ["dave"], why: "stopped sharing it" },
      // the downloader's reason is the line under the status already
      { names: ["SpotiFLAC"], why: "" },
    ])
  })

  test("no text run shows twice", () => {
    const withFree: Hunt = { ...free("internet-archive"), message: "Nobody is sharing it yet" }
    const counted: Hunt = {
      ...hunt("watching"),
      message: "5 copies didn't work out",
      attempts: [1, 2, 3, 4, 5].map((n) => attempt(`user${n}`, `user${n} declined: Queue full`)),
    }
    const fixtures: [Hunt, string?][] = [
      [missed()],
      [missed(), "Your server is busy. Try again in a moment."],
      [counted],
      [withFree],
      [hunt("needs-pick", 2)],
      [hunt("downloading")],
      [hunt("review")],
    ]
    for (const [fixture, refused] of fixtures) {
      const shown = plan(fixture, admin, "SpotiFLAC", refused)
      const runs = [fixture.album, fixture.artist, shown.status]
      if (shown.reason) runs.push(shown.reason.text)
      if (shown.triedCount) runs.push(`Tried ${plural(shown.triedCount, "copy", "copies")}`)
      runs.push(...shown.tried.map((g) => `${g.names.join(", ")} ${g.why}`))
      const lowered = runs.map((r) => r.toLowerCase())
      expect([fixture.status, new Set(lowered).size]).toEqual([fixture.status, lowered.length])
    }
  })
})
