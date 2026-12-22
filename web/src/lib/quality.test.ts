// Run with `bun test`. Not part of the app's typecheck (see tsconfig.app.json).
import { describe, expect, test } from "bun:test"

import type { Candidate, Quality, ResolvedLink } from "./api"
import { compareBest, fullRelease, isComplete, isRepeat } from "./quality"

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

// quality_rank as delune-core computes it: hi-res > CD > lossy.
const RANKS = new Map<Quality, number>([[hiRes, 3_000], [cd, 2_000], [mp3, 320]])

function folder(id: string, quality: Quality, audio_files: number): Candidate {
  return {
    id, quality, audio_files, quality_rank: RANKS.get(quality) ?? 0,
    mixed_quality: false, free_slot: true, queue_length: 0, avg_speed: 0,
  } as unknown as Candidate
}

const ranked = (list: Candidate[], link?: ResolvedLink) =>
  [...list].sort(compareBest(fullRelease(list, link))).map((c) => c.id)

const album = (tracks: number) =>
  ({ kind: "album", title: "A", tracks: Array.from({ length: tracks }, (_, i) => ({ title: `t${i}` })) }) as unknown as ResolvedLink

describe("compareBest: full albums first, then the highest quality", () => {
  test("a full 16-bit FLAC album beats a 24-bit FLAC with 3 of 12 tracks", () => {
    const list = [folder("frag-24", hiRes, 3), folder("full-16", cd, 12), folder("full-16b", cd, 12)]
    expect(ranked(list)).toEqual(["full-16", "full-16b", "frag-24"])
  })

  test("complete copies rank by quality", () => {
    const list = [folder("mp3", mp3, 12), folder("cd", cd, 12), folder("hires", hiRes, 12)]
    expect(ranked(list)).toEqual(["hires", "cd", "mp3"])
  })

  test("all the tracks beat most of them, but bonus tracks don't count", () => {
    const list = [folder("most-24", hiRes, 7), folder("full-16", cd, 10), folder("bonus-16", cd, 11), folder("full-24", hiRes, 10)]
    expect(ranked(list)).toEqual(["full-24", "bonus-16", "full-16", "most-24"])
  })

  test("with a tracklist, a search of fragments has no complete copy", () => {
    const list = [folder("one", hiRes, 1), folder("two", cd, 2), folder("two-mp3", mp3, 2), folder("three", mp3, 3)]
    const full = fullRelease(list, album(12))
    expect(full).toEqual({ tracks: 12, known: true })
    expect(list.some((c) => isComplete(c, full))).toBe(false)
    expect(list.every((c) => isComplete(c, fullRelease(list)))).toBe(true)
    expect(ranked(list, album(12))).toEqual(["three", "two", "two-mp3", "one"])
  })

  test("12 of 12 beats 11 of 12, whatever the quality", () => {
    const list = [folder("hires-11", hiRes, 11), folder("cd-12", cd, 12), folder("hires-11b", hiRes, 11)]
    expect(ranked(list, album(12))[0]).toBe("cd-12")
  })

  test("bonus-track editions count as complete", () => {
    const list = [folder("standard-16", cd, 12), folder("deluxe-24", hiRes, 15)]
    expect(isComplete(list[1], fullRelease(list, album(12)))).toBe(true)
    expect(ranked(list, album(12))).toEqual(["deluxe-24", "standard-16"])
  })
})
