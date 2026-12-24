import { describe, expect, test } from "bun:test"

import type { Hunt, HuntAttempt } from "@/lib/api.generated"
import { canFetch, fetchLeads, fetchWithName, huntLabel, huntRequest, plainMissed, soulseekEmpty } from "@/lib/hunts"
import { placeholderHunt } from "@/lib/hunt-starts"

const attempt = (patch: Partial<HuntAttempt>): HuntAttempt => ({
  username: "Getter",
  folder: "",
  quality_label: null,
  job_id: "j1",
  outcome: "running",
  reason: null,
  picked: false,
  started_at: 0,
  free: null,
  external: "Getter",
  ...patch,
})

describe("a hunt that fell back to the outside downloader", () => {
  const base: Hunt = { ...placeholderHunt(huntRequest({ artist: "A", album: "B" }), "sam"), id: "h", looking_up: false }

  test("says who's fetching it, then how it went", () => {
    expect(huntLabel({ ...base, status: "downloading", download_id: "j1", attempts: [attempt({})] })).toBe(
      "Fetching with Getter",
    )
    const missed = attempt({ outcome: "failed", reason: "Over today's limit of 5", job_id: "" })
    // The status says the state alone; why is the plain reason line under it, once.
    expect(huntLabel({ ...base, status: "watching", attempts: [missed] })).toBe("Not found")
    expect(huntLabel({ ...base, status: "watching", attempts: [missed], message: "Getter: No results" })).toBe("Not found")
    expect(plainMissed({ ...base, status: "watching", attempts: [missed], message: "Getter: No results" })).toBe(
      "Getter couldn't find it",
    )
    expect(plainMissed({ ...base, status: "watching", attempts: [missed] })).toBe("Getter couldn't find it")
  })

  test("a Soulseek copy reads as before", () => {
    const soulseek = attempt({ username: "moon", external: null })
    expect(huntLabel({ ...base, status: "downloading", download_id: "j1", attempts: [soulseek] })).toBe("Downloading")
  })
})

describe("Fetch with the outside downloader", () => {
  const base: Hunt = { ...placeholderHunt(huntRequest({ artist: "A", album: "B" }), "sam"), id: "h", looking_up: false }

  test("only for the settings permission and a downloader that's ready", () => {
    const external = { name: "yt-dlp", ready: true }
    expect(fetchWithName({ permissions: { settings: true }, external })).toBe("yt-dlp")
    expect(fetchWithName({ permissions: { settings: false }, external })).toBeNull()
    expect(fetchWithName({ permissions: { settings: true }, external: { ...external, ready: false } })).toBeNull()
    expect(fetchWithName({ permissions: { settings: true }, external: null })).toBeNull()
  })

  test("again after a miss, while it waits, and leads only when Soulseek has nothing", () => {
    expect(canFetch(undefined)).toBe(true)
    expect(canFetch({ ...base, status: "watching" })).toBe(true)
    expect(canFetch({ ...base, status: "watching", fallback_tried: true })).toBe(true)
    expect(canFetch({ ...base, status: "downloading", download_id: "j1" })).toBe(false)
    expect(canFetch({ ...base, id: "starting:A\u0000B", status: "watching" })).toBe(false)
    expect(fetchLeads(undefined, true)).toBe(true)
    expect(fetchLeads(undefined, false)).toBe(false)
    expect(fetchLeads({ ...base, status: "watching" }, false)).toBe(true)
  })

  test("Soulseek has nothing when it couldn't be asked, too", () => {
    expect(soulseekEmpty({ status: "done", candidates: [] })).toBe(true)
    expect(soulseekEmpty({ status: "failed", candidates: [] })).toBe(true)
    expect(soulseekEmpty({ status: "running", candidates: [] })).toBe(false)
    expect(soulseekEmpty({ status: "failed", candidates: [1] })).toBe(false)
  })

  test("a new hunt can go straight to the downloader", () => {
    expect(huntRequest({ artist: "A", album: "B" }).via).toBe("soulseek")
    expect(huntRequest({ artist: "A", album: "B", via: "external" }).via).toBe("external")
  })
})
