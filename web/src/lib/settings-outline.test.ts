import { describe, expect, test } from "bun:test"

import { pageLabel } from "@/lib/back"
import { PRESETS } from "@/lib/roles"
import { movedSection, SETTINGS_GROUPS, settingsOutline } from "@/lib/settings-outline"

const lines = (permissions: Parameters<typeof settingsOutline>[0]) =>
  settingsOutline(permissions).map((s) => `${s.title}: ${s.groups.map((g) => g.title).join(", ")}`)

describe("settings outline", () => {
  test("admins see yours first, then each task, then About", () => {
    expect(lines(PRESETS.admin)).toEqual([
      "You: Account, Linked accounts, Notifications, Appearance",
      "Getting music: Integrations, Other sources, Automation",
      "Library: Library, Imports",
      "Soulseek: Sharing, Downloads",
      "Server: People, Connections, Services, Health",
      "About: Server",
    ])
  })

  test("members see only their own settings", () => {
    for (const role of [PRESETS.member, PRESETS.listener]) {
      expect(lines(role)).toEqual(["You: Account, Linked accounts, Notifications, Appearance, Never played"])
    }
    const ids = settingsOutline(PRESETS.member).flatMap((s) => s.groups.map((g) => g.id))
    for (const admin of ["integrations", "sources", "automation", "library", "imports", "sharing", "transfers", "people", "connections", "services", "health", "server"]) {
      expect(ids).not.toContain(admin)
    }
  })

  test("managers see what their permissions allow, no server settings", () => {
    expect(lines(PRESETS.manager)).toEqual([
      "You: Account, Linked accounts, Notifications, Appearance",
      "Library: Library",
      "Server: People",
      "About: Server",
    ])
    expect(lines({ ...PRESETS.member, delete: true })).toContain("Library: Library")
  })

  test("no group is in two places, and every title is short", () => {
    const ids = SETTINGS_GROUPS.map((g) => g.id)
    expect(new Set(ids).size).toBe(ids.length)
    for (const g of SETTINGS_GROUPS) expect(g.title.split(" ").length).toBeLessThanOrEqual(2)
  })

  test("old addresses land where the group lives now", () => {
    expect(movedSection("bandcamp")).toBe("linked-accounts")
    expect(movedSection("tidy")).toBe("library")
    expect(movedSection("library-check")).toBe("library")
    expect(movedSection("account")).toBeNull()
    expect(movedSection("constructor")).toBeNull()
    expect(pageLabel("/settings/bandcamp")).toBe("Linked accounts")
    expect(pageLabel("/settings/imports")).toBe("Imports")
    expect(pageLabel("/settings/nothing")).toBe("Settings")
  })
})
