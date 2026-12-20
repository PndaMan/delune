// Run with `bun test`. Not part of the app's typecheck (see tsconfig.app.json).
import { describe, expect, test } from "bun:test"

import { qualityTier, upgradeTo } from "./upgrades"

describe("qualityTier", () => {
  test("more than 16 bits or 48 kHz is hi-res", () => {
    expect(qualityTier("FLAC 24/96")).toBe("hires")
    expect(qualityTier("FLAC 24/44.1")).toBe("hires")
    expect(qualityTier("FLAC 16/88.2")).toBe("hires")
  })
  test("CD quality and a bare codec are lossless", () => {
    expect(qualityTier("FLAC 16/44.1")).toBe("lossless")
    expect(qualityTier("FLAC 16/48")).toBe("lossless")
    expect(qualityTier("FLAC")).toBe("lossless")
  })
})

describe("upgradeTo", () => {
  test("a copy found ahead is what the row points at", () => {
    expect(upgradeTo({ target: "lossless", better: "FLAC 24/96" })).toEqual({
      label: "FLAC 24/96",
      tier: "hires",
      found: true,
    })
    expect(upgradeTo({ target: "hi-res", better: "FLAC 16/44.1" })).toEqual({
      label: "FLAC 16/44.1",
      tier: "lossless",
      found: true,
    })
  })
  test("nothing found yet points at what the hunt wants", () => {
    expect(upgradeTo({ target: "lossless", better: null })).toEqual({ label: "FLAC", tier: "lossless", found: false })
    expect(upgradeTo({ target: "hi-res", better: null })).toEqual({ label: "Hi-res FLAC", tier: "hires", found: false })
    expect(upgradeTo({ target: "any", better: "  " })).toEqual({ label: "FLAC", tier: "lossless", found: false })
  })
})
