import type { Permissions } from "@/lib/api"

// Settings, in the order people look for things: yours first, then what someone running delune
// manages, by task, then About. The iPhone's Profile has the same sections in the same order
// (ios/Delune/Screens/Settings/SettingsOutline.swift); web/test/ios-consistency.test.ts checks.
// Which groups someone sees follows the permissions the server hands out.

export const SETTINGS_SECTIONS = [
  { id: "you", title: "You" },
  { id: "music", title: "Getting music" },
  { id: "library", title: "Library" },
  { id: "soulseek", title: "Soulseek" },
  { id: "server", title: "Server" },
  { id: "about", title: "About" },
] as const

export type SettingsSectionId = (typeof SETTINGS_SECTIONS)[number]["id"]

/** Anything the library pages need: tidying, storage, upgrades or import options. */
export const managesLibrary = (p: Permissions) => p.settings || p.delete || p.people || p.approve

const anyone = () => true

export const SETTINGS_GROUPS = [
  { id: "account", section: "you", title: "Account", needs: anyone },
  { id: "linked-accounts", section: "you", title: "Linked accounts", needs: anyone },
  { id: "notifications", section: "you", title: "Notifications", needs: anyone },
  { id: "appearance", section: "you", title: "Appearance", needs: anyone },
  // Everyone else has it in Library.
  { id: "unplayed", section: "you", title: "Never played", needs: (p: Permissions) => !managesLibrary(p) },
  { id: "integrations", section: "music", title: "Integrations", needs: (p: Permissions) => p.settings },
  { id: "sources", section: "music", title: "Other sources", needs: (p: Permissions) => p.settings },
  { id: "automation", section: "music", title: "Automation", needs: (p: Permissions) => p.settings },
  { id: "library", section: "library", title: "Library", needs: managesLibrary },
  { id: "imports", section: "library", title: "Imports", needs: (p: Permissions) => p.settings },
  { id: "sharing", section: "soulseek", title: "Sharing", needs: (p: Permissions) => p.settings },
  { id: "transfers", section: "soulseek", title: "Downloads", needs: (p: Permissions) => p.settings },
  { id: "people", section: "server", title: "People", needs: (p: Permissions) => p.people },
  { id: "connections", section: "server", title: "Connections", needs: (p: Permissions) => p.settings },
  { id: "services", section: "server", title: "Services", needs: (p: Permissions) => p.settings },
  { id: "health", section: "server", title: "Health", needs: (p: Permissions) => p.settings },
  // People managers see the addresses they hand out; changing them is a server setting.
  { id: "server", section: "about", title: "Server", needs: (p: Permissions) => p.settings || p.people },
] as const satisfies readonly {
  id: string
  section: SettingsSectionId
  title: string
  needs: (p: Permissions) => boolean
}[]

export type SettingsGroupId = (typeof SETTINGS_GROUPS)[number]["id"]

/** Older addresses and where they live now. */
export const SETTINGS_MOVED: Record<string, SettingsGroupId> = {
  tidy: "library",
  "library-check": "library",
  bandcamp: "linked-accounts",
}

/** Where a `/settings/<section>` address lives now; null when it's still there (or never was). */
export function movedSection(section: string): SettingsGroupId | null {
  return Object.prototype.hasOwnProperty.call(SETTINGS_MOVED, section) ? SETTINGS_MOVED[section] : null
}

/** The sections someone sees, each with its groups; empty sections left out. */
export function settingsOutline(permissions: Permissions) {
  return SETTINGS_SECTIONS.map((section) => ({
    ...section,
    groups: SETTINGS_GROUPS.filter((g) => g.section === section.id && g.needs(permissions)),
  })).filter((section) => section.groups.length > 0)
}

/** A group's title by its path name, for back buttons. */
export function settingsTitle(section: string): string | undefined {
  const id = movedSection(section) ?? section
  return SETTINGS_GROUPS.find((g) => g.id === id)?.title
}
