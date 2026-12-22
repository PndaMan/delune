// Run with `bun test`. Not part of the app's typecheck (see tsconfig.app.json).
import { describe, expect, test } from "bun:test"

import type { Candidate, Quality } from "./api"
import { compareBest, isRepeat } from "./quality"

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

describe("compareBest", () => {
  const folder = (id: string, quality: Quality, audio_files: number) =>
    ({
      id,
      quality,
      audio_files,
      quality_rank: quality.codec === "flac" ? 300 : 100,
      mixed_quality: false,
      free_slot: true,
      queue_length: 0,
      avg_speed: 0,
    }) as Candidate
  const order = (list: Candidate[]) => [...list].sort(compareBest(10)).map((c) => c.id)

  test("a complete MP3 beats a FLAC missing tracks", () => {
    expect(order([folder("flac-9", cd, 9), folder("mp3-10", mp3, 10)])).toEqual(["mp3-10", "flac-9"])
  })

  test("between complete albums, FLAC beats MP3", () => {
    expect(order([folder("mp3-10", mp3, 10), folder("flac-12", cd, 12)])).toEqual(["flac-12", "mp3-10"])
  })

  test("an incomplete album with more tracks beats one with fewer", () => {
    expect(order([folder("flac-4", cd, 4), folder("mp3-8", mp3, 8)])).toEqual(["mp3-8", "flac-4"])
  })
})
