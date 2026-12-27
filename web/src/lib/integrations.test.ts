import { describe, expect, test } from "bun:test"

import type { Integration } from "@/lib/api.generated"
import { huntPlan, type PlanViewer } from "@/lib/hunt-plan"
import { placeholderHunt } from "@/lib/hunt-starts"
import { huntRequest } from "@/lib/hunts"
import { argsFrom, moved, rowStatus, stateLine } from "@/lib/integrations"
import { PRESETS } from "@/lib/roles"

const base: Integration = {
  provider: "deezer",
  name: "Deezer",
  enabled: true,
  state: "not-connected",
  credential_set: false,
  account: null,
  checked_at: null,
  last_error: null,
  credential_kind: "line",
  program: "/opt/delune-rip/delune-rip",
  args: { check: ["check", "{provider}"], fetch: [], login: [] },
  per_day: 20,
  used_today: 0,
  position: 1,
  in_use: false,
}

describe("integration state line", () => {
  test("says who it's connected as, the plan and lossless", () => {
    const account = { account: "fake-user", plan: "Premium", lossless: true }
    expect(stateLine({ ...base, state: "connected", credential_set: true, account })).toBe(
      "Connected as fake-user · Premium · lossless",
    )
  })
  test("a plan without lossless is said, not an error", () => {
    const account = { account: "fake-user", plan: "Free", lossless: false }
    expect(stateLine({ ...base, state: "connected", credential_set: true, account })).toBe(
      "Connected as fake-user · Free · lossless not on this plan",
    )
  })
  test("not connected, not checked, needs reconnecting", () => {
    expect(stateLine(base)).toBe("Not connected")
    expect(stateLine({ ...base, credential_set: true })).toBe("Not checked yet")
    expect(stateLine({ ...base, state: "needs-reconnect", credential_set: true })).toBe("Needs reconnecting")
  })
})

describe("integration row status", () => {
  const account = { account: "fake-user", plan: "Premium", lossless: true }
  test("needing reconnecting is said once", () => {
    const last_error = "Deezer refused the login. Connect it again."
    const refused = { ...base, state: "needs-reconnect" as const, credential_set: true, last_error }
    expect(rowStatus(refused)).toEqual({ line: "Needs reconnecting", tone: "bad", note: null })
  })
  test("a connected service switched off says hunts skip it", () => {
    const off = { ...base, state: "connected" as const, credential_set: true, account, enabled: false }
    expect(rowStatus(off).note).toBe("Off. Hunts skip it.")
    expect(rowStatus({ ...off, enabled: true }).note).toBeNull()
  })
  test("a check that went wrong says why", () => {
    const failed = { ...base, credential_set: true, last_error: "The downloader didn't say which account it found." }
    expect(rowStatus(failed)).toEqual({ line: "Not checked yet", tone: "muted", note: failed.last_error })
  })
})

describe("integration order", () => {
  test("moves one place, staying in bounds", () => {
    const order = ["deezer", "qobuz", "tidal"] as const
    expect(moved(order, "qobuz", -1)).toEqual(["qobuz", "deezer", "tidal"])
    expect(moved(order, "tidal", 1)).toEqual(["deezer", "qobuz", "tidal"])
    expect(moved(order, "deezer", -1)).toEqual(["deezer", "qobuz", "tidal"])
  })
  test("arguments are one per line", () => {
    expect(argsFrom("fetch\n {provider} \n\n--out\n{output}")).toEqual(["fetch", "{provider}", "--out", "{output}"])
  })
})

describe("fetch with a service", () => {
  const admin: PlanViewer = { permissions: PRESETS.admin, can_import: true, username: "sam", admin: true }
  const waiting = {
    ...placeholderHunt(huntRequest({ artist: "Burial", album: "Untrue" }), "sam"),
    id: "h1",
    looking_up: false,
    status: "watching" as const,
  }
  const deezer = [{ provider: "deezer" as const, name: "Deezer" }]
  test("each connected service is in the menu of a waiting hunt", () => {
    const plan = huntPlan(waiting, admin, null, null, deezer)
    expect(plan.menu).toContainEqual({ kind: "fetch-with", provider: "deezer", name: "Deezer" })
  })
  test("not while it downloads", () => {
    const plan = huntPlan({ ...waiting, status: "downloading", download_id: "j" }, admin, null, null, deezer)
    expect(plan.menu.some((m) => m.kind === "fetch-with")).toBe(false)
  })
})
