// Run with `bun test`. Not part of the app's typecheck (see tsconfig.app.json).
import { describe, expect, test } from "bun:test"

import type { Quality } from "./api"
import { isRepeat } from "./quality"

const mp3: Quality = { codec: "mp3", bit_depth: null, sample_rate: null, bitrate_kbps: 320, vbr: false }
const cd: Quality = { codec: "flac", bit_depth: 16, sample_rate: 44_100, bitrate_kbps: null, vbr: false }
const hiRes: Quality = { codec: "flac", bit_depth: 24, sample_rate: 96_000, bitrate_kbps: null, vbr: false }

describe("isRepeat", () => {
  test("the same tier or below repeats the library's copy", () => {
    expect(isRepeat(cd, cd)).toBe(true)
    expect(isRepeat(cd, mp3)).toBe(true)
    expect(isRepeat(hiRes, cd)).toBe(true)
  })

  test("a better copy is an upgrade", () => {
    expect(isRepeat(mp3, cd)).toBe(false)
    expect(isRepeat(cd, hiRes)).toBe(false)
  })

  test("unknown quality is no upgrade", () => {
    expect(isRepeat(null, hiRes)).toBe(true)
    expect(isRepeat(cd, null)).toBe(true)
  })
})
