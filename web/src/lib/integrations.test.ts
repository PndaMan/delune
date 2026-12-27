import { describe, expect, test } from "bun:test"

import type { Integration } from "@/lib/api.generated"
import { huntPlan, type PlanViewer } from "@/lib/hunt-plan"
import { placeholderHunt } from "@/lib/hunt-starts"
import { huntRequest } from "@/lib/hunts"
import { argsFrom, moved, rowStatus, signInStatus, stateLine, switchUsable } from "@/lib/integrations"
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
  test("not connected, not checked, check failed, needs reconnecting", () => {
    expect(stateLine(base)).toBe("Not connected")
    expect(stateLine({ ...base, credential_set: true })).toBe("Not checked yet")
    expect(stateLine({ ...base, credential_set: true, checked_at: 1, last_error: "It broke." })).toBe("Check failed")
    expect(stateLine({ ...base, credential_set: true, checked_at: 1 })).toBe("Check failed")
    expect(stateLine({ ...base, credential_set: true, last_error: "Not installed." })).toBe("Check failed")
    expect(stateLine({ ...base, state: "connected", credential_set: true })).toBe("Connected")
    expect(stateLine({ ...base, state: "needs-reconnect", credential_set: true })).toBe("Needs reconnecting")
  })
})

describe("integration row status", () => {
  const account = { account: "fake-user", plan: "Premium", lossless: true }
  const connected = { ...base, state: "connected" as const, credential_set: true, account }
  test("needing reconnecting says why, once, and that hunts skip it while it's on", () => {
    const last_error = "Deezer refused the login. Connect it again."
    const refused = { ...base, state: "needs-reconnect" as const, credential_set: true, last_error }
    expect(rowStatus(refused)).toEqual({
      line: "Needs reconnecting",
      tone: "bad",
      note: "On, but hunts skip it until it's reconnected.",
      error: last_error,
    })
    expect(rowStatus({ ...refused, enabled: false }).note).toBeNull()
  })
  test("a connected service switched off says hunts skip it", () => {
    const off = { ...connected, enabled: false }
    expect(rowStatus(off).note).toBe("Off. Hunts skip it.")
    expect(rowStatus(connected)).toEqual({
      line: "Connected as fake-user · Premium · lossless",
      tone: "ok",
      note: null,
      error: null,
    })
  })
  test("a failed check on a connected service says why", () => {
    const failed = { ...connected, last_error: "Deezer stopped (exit 1): check broke on deezer" }
    expect(rowStatus(failed)).toMatchObject({ tone: "ok", error: failed.last_error })
  })
  test("switched on with a login whose check failed says hunts skip it", () => {
    const failed = { ...base, enabled: true, credential_set: true, checked_at: 1, last_error: "It broke." }
    expect(rowStatus(failed).note).toBe("On, but hunts skip it until its check passes.")
    expect(rowStatus({ ...failed, enabled: false }).note).toBeNull()
    expect(rowStatus({ ...base, enabled: true }).note).toBeNull()
  })
  test("a check that went wrong before it connected says so and why", () => {
    const failed = { ...base, credential_set: true, last_error: "The downloader didn't say which account it found." }
    expect(rowStatus(failed)).toMatchObject({ line: "Check failed", tone: "bad", error: failed.last_error })
  })
})

describe("integration switch", () => {
  test("usable only with a login that doesn't need reconnecting", () => {
    expect(switchUsable(base)).toBe(false)
    expect(switchUsable({ ...base, credential_set: true })).toBe(true)
    expect(switchUsable({ ...base, credential_set: true, state: "needs-reconnect" })).toBe(false)
  })
})

describe("sign in with a service", () => {
  const done = { state: "done" as const, open: null, code: null, error: null }
  const waiting = { state: "waiting" as const, open: "https://link.example.com/device", code: "ABCD-1234", error: null }
  test("an earlier sign-in's answer isn't shown before this one starts", () => {
    expect(signInStatus(false, done, undefined)).toBeUndefined()
  })
  test("once started, the latest answer shows", () => {
    expect(signInStatus(true, undefined, waiting)).toEqual(waiting)
    expect(signInStatus(true, done, waiting)).toEqual(done)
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
