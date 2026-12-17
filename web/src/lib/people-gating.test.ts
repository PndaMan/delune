import { describe, expect, test } from "bun:test"

import type { Me, Permissions, Person } from "@/lib/api"
import { mayEditQuota, mayInvite, mayResetPassword, PRESETS, roleOf, serverSettingsAccess } from "@/lib/roles"

const me = (permissions: Permissions, admin = false, mode: Me["mode"] = "navidrome"): Me =>
  ({ username: "max", admin, permissions, role: roleOf(admin, permissions), mode }) as Me

const person = (username: string, permissions: Permissions, admin = false): Person => ({
  username,
  name: null,
  admin,
  permissions,
  role: roleOf(admin, permissions),
  quota: { albums_per_day: 5, at_once: null },
  albums_today: 0,
  active: 0,
  last_login: 1,
  avatar: null,
  sessions: 0,
})

const admin = me(PRESETS.admin, true)
const manager = me(PRESETS.manager)
const member = me(PRESETS.member)
const sam = person("sam", PRESETS.member)
const otherManager = person("jo", PRESETS.manager)
const otherAdmin = person("ana", PRESETS.admin, true)

describe("reset password", () => {
  test("people managers reset people they outrank", () => {
    expect(mayResetPassword(admin, sam)).toBe(true)
    expect(mayResetPassword(manager, sam)).toBe(true)
    expect(mayResetPassword(admin, otherManager)).toBe(true)
  })

  test("never an admin, a fellow manager, themselves, or without people", () => {
    expect(mayResetPassword(admin, otherAdmin)).toBe(false)
    expect(mayResetPassword(manager, otherManager)).toBe(false)
    expect(mayResetPassword(manager, person("max", PRESETS.manager))).toBe(false)
    expect(mayResetPassword(member, sam)).toBe(false)
  })

  test("only when Navidrome holds the passwords", () => {
    expect(mayResetPassword(me(PRESETS.admin, true, "open"), sam)).toBe(false)
  })
})

describe("limits", () => {
  test("follow who may edit whom", () => {
    expect(mayEditQuota(manager, sam)).toBe(true)
    expect(mayEditQuota(manager, otherManager)).toBe(false)
    expect(mayEditQuota(admin, otherAdmin)).toBe(false)
    expect(mayEditQuota(member, sam)).toBe(false)
  })
})

describe("invite", () => {
  test("Navidrome admins only", () => {
    expect(mayInvite(admin)).toBe(true)
    expect(mayInvite(manager)).toBe(false)
    expect(mayInvite(me(PRESETS.admin, true, "open"))).toBe(false)
  })
})

describe("server settings", () => {
  test("settings edits, people only reads, everyone else sees nothing", () => {
    expect(serverSettingsAccess(admin)).toBe("edit")
    expect(serverSettingsAccess(me({ ...PRESETS.member, settings: true }))).toBe("edit")
    expect(serverSettingsAccess(manager)).toBe("read")
    expect(serverSettingsAccess(member)).toBeNull()
  })
})
