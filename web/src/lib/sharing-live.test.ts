import { describe, expect, test } from "bun:test"

import { canControlSharing, clampSlots, withoutBlocked } from "@/lib/sharing-live"

describe("sharing controls", () => {
  test("only people who manage settings get them", () => {
    expect(canControlSharing({ settings: true })).toBe(true)
    expect(canControlSharing({ settings: false })).toBe(false)
    expect(canControlSharing({})).toBe(false)
    expect(canControlSharing(undefined)).toBe(false)
  })

  test("upload slots stay in the server's range", () => {
    expect(clampSlots(0)).toBe(1)
    expect(clampSlots(4)).toBe(4)
    expect(clampSlots(99)).toBe(20)
  })

  test("unblocking matches names without case and keeps everyone else", () => {
    expect(withoutBlocked(["Leech.King", "grabber99"], "leech.king")).toEqual(["grabber99"])
    expect(withoutBlocked(["grabber99"], "someone")).toEqual(["grabber99"])
  })
})
