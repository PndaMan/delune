import { describe, expect, test } from "bun:test"

import type { Me, Permissions, Person } from "@/lib/api"
import { canRemove, firstName, mayEdit, mayGrant, mayPickRole, personLine, PRESETS, roleOf } from "@/lib/roles"

const me = (permissions: Permissions, admin = false): Me =>
  ({ username: "max", admin, permissions, role: roleOf(admin, permissions) }) as Me

const person = (username: string, permissions: Permissions, extra: Partial<Person> = {}): Person => ({
  username,
  name: null,
  admin: false,
  permissions,
  role: roleOf(false, permissions),
  quota: { albums_per_week: null, at_once: null },
  albums_this_week: 0,
  active: 0,
  last_login: 1,
  avatar: null,
  sessions: 0,
  ...extra,
})

describe("roles", () => {
  test("presets read back as themselves, anything else as custom", () => {
    expect(roleOf(false, PRESETS.manager)).toBe("manager")
    expect(roleOf(false, PRESETS.member)).toBe("member")
    expect(roleOf(false, PRESETS.listener)).toBe("listener")
    expect(roleOf(true, PRESETS.listener)).toBe("admin")
    expect(roleOf(false, { ...PRESETS.member, soulseek: true })).toBe("custom")
  })

  test("only people holders edit, never themselves, admins, or other people holders", () => {
    const manager = me(PRESETS.manager)
    expect(mayEdit(me(PRESETS.member), person("sam", PRESETS.listener))).toBe(false)
    expect(mayEdit(manager, person("sam", PRESETS.listener))).toBe(true)
    expect(mayEdit(manager, person("max", PRESETS.manager))).toBe(false)
    expect(mayEdit(manager, person("ann", PRESETS.listener, { admin: true }))).toBe(false)
    expect(mayEdit(manager, person("kim", PRESETS.manager))).toBe(false)
    expect(mayEdit(me(PRESETS.admin, true), person("kim", PRESETS.manager))).toBe(true)
  })

  test("non-admins only grant what they hold, and never people or settings", () => {
    const helper = me({ ...PRESETS.member, people: true, approve: true })
    expect(mayGrant(helper, "approve")).toBe(true)
    expect(mayGrant(helper, "delete")).toBe(false)
    expect(mayGrant(helper, "people")).toBe(false)
    expect(mayGrant(helper, "settings")).toBe(false)
    expect(mayGrant(me(PRESETS.admin, true), "settings")).toBe(true)
    // Manager switches people on, which only admins may.
    expect(mayPickRole(me(PRESETS.manager), PRESETS.member, "manager")).toBe(false)
    expect(mayPickRole(me(PRESETS.manager), PRESETS.member, "listener")).toBe(true)
  })

  test("names and the line under them", () => {
    expect(firstName({ username: "sam", name: "Sam Smith" })).toBe("Sam")
    expect(firstName({ username: "sam", name: " " })).toBe("sam")
    expect(personLine(person("sam", PRESETS.member, { last_login: 0 }))).toBe("Not signed in yet")
    expect(personLine(person("sam", PRESETS.member, { albums_this_week: 4 }))).toBe("Member, 4 this week")
    expect(personLine(person("sam", PRESETS.member, { active: 2, albums_this_week: 4 }))).toBe("Member, 2 on the way")
  })

  test("removing someone else's things needs delete", () => {
    expect(canRemove(me(PRESETS.member), "max")).toBe(true)
    expect(canRemove(me(PRESETS.member), "sam")).toBe(false)
    expect(canRemove(me({ ...PRESETS.member, delete: true }), "sam")).toBe(true)
  })
})
