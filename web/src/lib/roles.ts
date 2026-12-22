/**
 * Roles and the rules for who may change whom, mirroring the server (ADR 0007). The
 * server is the real gate; these only decide what the web shows. Kept free of React so
 * `bun test` can check them.
 */
import type { Me, Permissions, Person, Role } from "@/lib/api"

/** The nine switches, in the order People shows them. */
export type PermissionKey = Exclude<keyof Permissions, "manage">

export const PERMISSION_LABELS: readonly { key: PermissionKey; label: string }[] = [
  { key: "search", label: "Search" },
  { key: "download", label: "Download" },
  { key: "request", label: "Ask for albums" },
  { key: "skip_approval", label: "Import without review" },
  { key: "approve", label: "Approve for others" },
  { key: "delete", label: "Delete from the library" },
  { key: "people", label: "Manage people" },
  { key: "settings", label: "Server settings" },
  { key: "soulseek", label: "Soulseek" },
]

export const ROLE_LABELS: Record<Role, string> = {
  admin: "Admin",
  manager: "Manager",
  member: "Member",
  listener: "Listener",
  custom: "Custom",
}

const NONE: Permissions = {
  search: false,
  download: false,
  skip_approval: false,
  request: false,
  approve: false,
  delete: false,
  people: false,
  settings: false,
  soulseek: false,
  manage: false,
}

/** What each preset switches on. Admin is everything, and only Navidrome makes one. */
export const PRESETS: Record<Exclude<Role, "custom">, Permissions> = {
  admin: {
    search: true,
    download: true,
    skip_approval: true,
    request: true,
    approve: true,
    delete: true,
    people: true,
    settings: true,
    soulseek: true,
    manage: true,
  },
  manager: {
    search: true,
    download: true,
    skip_approval: true,
    request: true,
    approve: true,
    delete: true,
    people: true,
    settings: false,
    soulseek: true,
    manage: true,
  },
  member: { ...NONE, search: true, download: true, request: true },
  listener: { ...NONE, request: true },
}

const KEYS = PERMISSION_LABELS.map((p) => p.key)

function same(a: Permissions, b: Permissions) {
  return KEYS.every((key) => a[key] === b[key])
}

/** The role these permissions read as: a preset when they match one, otherwise Custom. */
export function roleOf(admin: boolean, permissions: Permissions): Role {
  if (admin) return "admin"
  for (const role of ["manager", "member", "listener"] as const) {
    if (same(PRESETS[role], permissions)) return role
  }
  return "custom"
}

/** Whether `me` may change `person`'s switches, role or sessions at all. */
export function mayEdit(me: Me, person: Person): boolean {
  if (!me.permissions.people) return false
  if (person.username === me.username) return false
  if (person.admin) return false
  if (!me.admin && person.permissions.people) return false
  return true
}

/** Whether `me` may flip one switch, on anyone they may edit. */
export function mayGrant(me: Me, key: PermissionKey): boolean {
  if (me.admin) return true
  if (key === "people" || key === "settings") return false
  return me.permissions[key]
}

/** Whether `me` may set someone (or the member defaults) to `role` from `current`. */
export function mayPickRole(me: Me, current: Permissions, role: Exclude<Role, "custom" | "admin">): boolean {
  if (me.admin) return true
  const next = PRESETS[role]
  return KEYS.every((key) => current[key] === next[key] || mayGrant(me, key))
}

/** "Sam Smith" → "Sam"; falls back to the username. */
export function firstName(person: { username: string; name: string | null }): string {
  return person.name?.trim().split(/\s+/)[0] || person.username
}

/** The line under someone in People: their role, then what's going on with them. */
export function personLine(person: Person): string {
  if (!person.last_login) return "Not signed in yet"
  const role = ROLE_LABELS[person.role]
  if (person.active > 0) return `${role}, ${person.active} on the way`
  if (person.albums_today > 0) return `${role}, ${person.albums_today} today`
  return role
}

/** Whether someone may cancel or remove a thing `owner` started. */
export function canRemove(me: Me, owner: string | null | undefined): boolean {
  return me.permissions.delete || owner === me.username
}

/**
 * Whether `me` sees "Reset password" on `person`: the same people `mayEdit` allows
 * (never an admin, never themselves), and only when Navidrome holds the passwords.
 */
export function mayResetPassword(me: Me, person: Person): boolean {
  return me.mode === "navidrome" && mayEdit(me, person)
}

/** Whether `me` may change `person`'s limits. */
export function mayEditQuota(me: Me, person: Person): boolean {
  return mayEdit(me, person)
}

/** Whether `me` may make someone a Navidrome account: only its admins. */
export function mayInvite(me: Me): boolean {
  return me.mode === "navidrome" && me.admin && me.permissions.people
}

/** What `me` may do with Settings → Server: change it, only look, or nothing. */
export function serverSettingsAccess(me: Me): "edit" | "read" | null {
  if (me.permissions.settings) return "edit"
  if (me.permissions.people) return "read"
  return null
}

/**
 * Whether Review is for `permissions`: the server imports only for someone with approve, or
 * their own downloads, which need download. A listener's albums are picked and imported for them.
 */
export function mayReview(permissions: Permissions): boolean {
  return permissions.approve || permissions.download
}

/** The rail's pages for someone with `permissions`, in order. */
export function railEntries(permissions: Permissions): string[] {
  return [
    "/",
    "/downloads",
    ...(mayReview(permissions) ? ["/review"] : []),
    ...(permissions.soulseek ? ["/soulseek"] : []),
  ]
}
