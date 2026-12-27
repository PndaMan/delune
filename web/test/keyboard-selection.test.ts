// The search list's keyboard selection, while the list re-sorts under it.
import { describe, expect, test } from "bun:test"

import { selectedIndex } from "@/components/results/result-list"
import type { Candidate } from "@/lib/api"

const folder = (id: string) => ({ id }) as Candidate

describe("keyboard selection", () => {
  test("follows the folder, not its place, when the list re-sorts", () => {
    const [a, b, c] = ["north", "east", "west"].map(folder)
    expect(selectedIndex([a, b, c], "east")).toBe(1)
    expect(selectedIndex([b, c, a], "east")).toBe(0)
    expect(selectedIndex([c, a, b], "east")).toBe(2)
    // Gone from the list (filtered out): the top row.
    expect(selectedIndex([a, c], "east")).toBe(0)
    expect(selectedIndex([a, c], null)).toBe(0)
  })
})
