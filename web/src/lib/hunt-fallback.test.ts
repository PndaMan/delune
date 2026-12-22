import { describe, expect, test } from "bun:test"

import type { Hunt, HuntAttempt } from "@/lib/api.generated"
import { huntLabel, huntRequest } from "@/lib/hunts"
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
    expect(huntLabel({ ...base, status: "watching", attempts: [missed] })).toBe("Not found with Getter")
  })

  test("a Soulseek copy reads as before", () => {
    const soulseek = attempt({ username: "moon", external: null })
    expect(huntLabel({ ...base, status: "downloading", download_id: "j1", attempts: [soulseek] })).toBe("Downloading")
  })
})
