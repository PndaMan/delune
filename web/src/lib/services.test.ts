import { describe, expect, test } from "bun:test"

import { serviceLine, type ServiceStatus } from "@/lib/services"

const ago = () => "5 min ago"
const row = (over: Partial<ServiceStatus>): ServiceStatus => ({
  id: "navidrome",
  name: "Navidrome",
  state: "connected",
  reason: null,
  checked_at: 1,
  ...over,
})

describe("service rows", () => {
  test("say nothing when it works", () => {
    expect(serviceLine(row({}), undefined, ago)).toBeNull()
    expect(serviceLine(row({ state: "not-set-up", checked_at: null }), undefined, ago)).toBeNull()
  })

  test("give the reason and when it was checked when it fails", () => {
    expect(serviceLine(row({ state: "failing", reason: "Couldn't connect" }), undefined, ago)).toBe(
      "Couldn't connect, 5 min ago",
    )
  })

  test("show a test's result instead", () => {
    const failing = row({ state: "failing", reason: "Couldn't connect" })
    expect(serviceLine(failing, row({ reason: "Version 0.58" }), ago)).toBe("Version 0.58")
  })
})
