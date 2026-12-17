import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"

import { parseWords, threeWords } from "@/lib/passwords"
import { quotaLabel, stepQuota } from "@/lib/quota"

const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8")

describe("three-word passwords", () => {
  test("the web's word list is the server's", () => {
    expect(read("./words.txt")).toBe(read("../../../crates/delune-server/src/words.txt"))
  })

  test("three words from the list, long enough", () => {
    const words = parseWords(read("./words.txt"))
    expect(words.length).toBe(7772)
    const password = threeWords(words)
    const parts = password.split("-")
    expect(parts.length).toBe(3)
    expect(parts.every((p) => words.includes(p))).toBe(true)
    expect(password.length).toBeGreaterThanOrEqual(8)
    expect(threeWords(words)).not.toBe(threeWords(words))
  })

  test("skips the values that would favour some words", () => {
    let calls = 0
    const random = (bytes: Uint32Array<ArrayBuffer>) => {
      bytes[0] = calls++ === 0 ? 0xffffffff : 4
      return bytes
    }
    expect(threeWords(["a", "b", "c"], random)).toBe("b-b-b")
  })
})

describe("limits", () => {
  test("steps stay at one or more, and No limit starts at the usual", () => {
    expect(stepQuota(null, "albums_per_day", 1)).toBe(5)
    expect(stepQuota(null, "at_once", 1)).toBe(2)
    expect(stepQuota(1, "at_once", -1)).toBe(1)
    expect(stepQuota(5, "albums_per_day", -1)).toBe(4)
    expect(quotaLabel(5, "albums_per_day")).toBe("5 a day")
    expect(quotaLabel(2, "at_once")).toBe("2 at once")
    expect(quotaLabel(null, "at_once")).toBe("No limit")
  })
})
