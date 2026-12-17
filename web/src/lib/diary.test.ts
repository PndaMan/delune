import { describe, expect, test } from "bun:test"

import type { DiaryEntry } from "@/lib/api.generated"
import { dayOf, groupByMonth, loggedLine, shownStars } from "@/lib/diary"

const at = (y: number, m: number, d: number) => Math.floor(new Date(y, m, d, 12).getTime() / 1000)

const entry = (id: string, logged_at: number): DiaryEntry => ({
  id,
  album_id: `al-${id}`,
  album: id,
  artist: null,
  year: null,
  cover: null,
  logged_at,
  source: "played",
  rating: null,
  suggested: null,
  note: null,
})

describe("diary", () => {
  const now = new Date(2026, 11, 17)

  test("groups by month, newest first, with the year only for past years", () => {
    const groups = groupByMonth(
      [entry("a", at(2026, 10, 3)), entry("b", at(2026, 11, 17)), entry("c", at(2025, 11, 1)), entry("d", at(2026, 11, 2))],
      now,
    )
    expect(groups.map((g) => g.label)).toEqual(["December", "November", "December 2025"])
    expect(groups[0].entries.map((e) => e.id)).toEqual(["b", "d"])
  })

  test("day and weekday", () => {
    expect(dayOf(at(2026, 11, 17))).toEqual({ day: 17, weekday: "Thu" })
  })

  test("logged line", () => {
    expect(loggedLine(at(2026, 11, 17), now)).toBe("Logged 17 Dec")
    expect(loggedLine(at(2025, 0, 5), now)).toBe("Logged 5 Jan 2025")
  })

  test("a rating wins; a suggestion shows faded; neither shows nothing", () => {
    expect(shownStars({ rating: 4, suggested: 2 })).toEqual({ value: 4, suggested: false })
    expect(shownStars({ rating: null, suggested: 3 })).toEqual({ value: 3, suggested: true })
    expect(shownStars({ rating: null, suggested: null })).toBeNull()
    expect(shownStars({ rating: 9, suggested: null })).toEqual({ value: 5, suggested: false })
  })
})
