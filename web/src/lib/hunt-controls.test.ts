import { describe, expect, test } from "bun:test"

import type { Hunt, HuntOption } from "@/lib/api.generated"
import { huntRequest, huntControls, huntLabel, type HuntViewer } from "@/lib/hunts"
import { placeholderHunt } from "@/lib/hunt-starts"
import { PRESETS } from "@/lib/roles"

const admin: HuntViewer = { permissions: PRESETS.admin, can_import: true }
const listener: HuntViewer = { permissions: PRESETS.listener, can_import: false }

const option = { candidate: { id: "c1" }, matched: 11, expected: 12, problems: [] } as unknown as HuntOption
const base: Hunt = { ...placeholderHunt(huntRequest({ artist: "A", album: "B" }), "sam"), id: "h", looking_up: false }
const pick: Hunt = { ...base, status: "needs-pick", options: [option] }
const lossy: Hunt = { ...base, status: "watching", no_flac: true, options: [option] }

describe("a hunt for someone who may only ask", () => {
  test("shows no pick, Get anyway, Search again or tried copies", () => {
    for (const hunt of [pick, lossy, { ...base, status: "watching" as const }]) {
      expect(huntControls(listener, hunt)).toMatchObject({ pick: false, anyway: false, retry: false, tried: false, waitsOnYou: false })
    }
  })

  test("reads Being looked at, then Downloading, then Ready", () => {
    expect(huntLabel(pick, listener)).toBe("Being looked at")
    expect(huntLabel({ ...base, status: "downloading" }, listener)).toBe("Downloading")
    expect(huntLabel({ ...base, status: "review" }, listener)).toBe("Ready")
  })
})

describe("a hunt for an admin", () => {
  test("shows the copies to pick, Search again and tried copies", () => {
    expect(huntControls(admin, pick)).toMatchObject({ pick: true, anyway: false, retry: true, tried: true, waitsOnYou: true })
    expect(huntControls(admin, lossy)).toMatchObject({ pick: false, anyway: true, retry: true })
  })

  test("reads Pick a copy and Ready to review", () => {
    expect(huntLabel(pick, admin)).toBe("Pick a copy")
    expect(huntLabel({ ...base, status: "review" }, admin)).toBe("Ready to review")
  })
})
