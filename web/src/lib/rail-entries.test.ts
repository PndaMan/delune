import { describe, expect, test } from "bun:test"

import { PRESETS, railEntries } from "@/lib/roles"

describe("rail entries", () => {
  test("admins and managers get Review and Soulseek", () => {
    for (const role of ["admin", "manager"] as const) {
      expect(railEntries(PRESETS[role])).toEqual(["/", "/downloads", "/review", "/soulseek"])
    }
  })

  test("members review their own downloads", () => {
    expect(railEntries(PRESETS.member)).toEqual(["/", "/downloads", "/review"])
  })

  test("listeners get no Review", () => {
    expect(railEntries(PRESETS.listener)).toEqual(["/", "/downloads"])
  })

  test("approving others' downloads is enough for Review", () => {
    expect(railEntries({ ...PRESETS.listener, approve: true })).toContain("/review")
  })
})
