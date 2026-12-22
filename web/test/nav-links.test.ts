import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import { cameFromLabel, forgetNavigation, nameForBack, noteNavigation, pageLabel } from "../src/lib/back"

// The web's routes and the iPhone's link table (ios/DeluneTests/Fixtures/links.json) must
// agree: every route has a row, and every row's link really is that route. The iPhone's
// LinkTableTests checks each row lands where it says, so a web link opens the same page
// on both.

const root = join(import.meta.dir, "..", "..")
const router = readFileSync(join(root, "web/src/router.tsx"), "utf8")
const table = JSON.parse(readFileSync(join(root, "ios/DeluneTests/Fixtures/links.json"), "utf8")) as {
  links: { route: string | null; link: string; ios: string }[]
}

/** Every route's full path, from router.tsx's createRoute calls. */
function routes(): string[] {
  const found = new Map<string, { parent: string; path: string }>()
  for (const match of router.matchAll(
    /const (\w+) = createRoute\(\{\s*getParentRoute: \(\) => (\w+),\s*path: "([^"]*)"/g,
  )) {
    found.set(match[1], { parent: match[2], path: match[3] })
  }
  const full = (name: string): string => {
    const route = found.get(name)
    if (!route) return ""
    const parent = full(route.parent)
    const path = route.path === "/" && parent ? "" : route.path
    return (parent + path).replace(/\/+/g, "/") || "/"
  }
  return [...new Set([...found.keys()].map(full))]
}

/** A route as a regular expression: each `$param` is one path segment, the rest literal. */
const pattern = (route: string) =>
  new RegExp(
    `^${route
      .split("/")
      .map((part) => (part.startsWith("$") ? "[^/]+" : part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")))
      .join("/")}/?$`,
  )

describe("web routes and the iPhone's links", () => {
  test("router.tsx parses", () => {
    expect(routes()).toContain("/album/$artist/$title")
    expect(routes()).toContain("/soulseek/messages/$username")
    expect(routes().length).toBeGreaterThan(25)
  })

  test("every web route has a row in the link table", () => {
    const listed = new Set(table.links.map((row) => row.route))
    expect(routes().filter((route) => !listed.has(route))).toEqual([])
  })

  test("every row names a real route, and its link is that route", () => {
    const known = new Set(routes())
    for (const row of table.links) {
      if (row.route === null) continue
      expect(known.has(row.route)).toBe(true)
      const path = new URL(row.link, "https://delune.example").pathname
      expect({ link: row.link, matches: pattern(row.route).test(path) }).toEqual({ link: row.link, matches: true })
    }
  })

  test("iPhone-only links aren't web routes", () => {
    const known = routes().map(pattern)
    for (const row of table.links.filter((r) => r.route === null && r.link.startsWith("/"))) {
      expect({ link: row.link, web: known.some((p) => p.test(row.link)) }).toEqual({ link: row.link, web: false })
    }
  })
})

describe("back names where you came from", () => {
  test("page labels", () => {
    expect(pageLabel("/")).toBe("Search")
    expect(pageLabel("/artist/Four%20Tet")).toBe("Four Tet")
    expect(pageLabel("/album/Burial/Untrue")).toBe("Untrue")
    expect(pageLabel("/review")).toBe("Review")
    expect(pageLabel("/radar")).toBe("New releases")
    expect(pageLabel("/stats")).toBe("Your library")
    expect(pageLabel("/soulseek/users/crate.digger")).toBe("crate.digger")
    expect(pageLabel("/soulseek/messages/vinylghost")).toBe("vinylghost")
    expect(pageLabel("/soulseek/rooms")).toBe("Soulseek")
    expect(pageLabel("/settings")).toBe("Settings")
    expect(pageLabel("/settings/connections")).toBe("Connections")
    expect(pageLabel("/shelf/because-untrue", { title: "Because you play Untrue" })).toBe("Because you play Untrue")
  })

  const at = (pathname: string, key: string, search = "") => ({ pathname, search, state: { __TSR_key: key } })

  test("a push remembers the page it came from; a redirect keeps it", () => {
    forgetNavigation()
    noteNavigation(at("/", "a", "?q=burial"), at("/album/Burial/Untrue", "b"), "PUSH")
    expect(cameFromLabel(at("/album/Burial/Untrue", "b"))).toBe("Search")
    noteNavigation(at("/album/Burial/Untrue", "b"), at("/artist/Burial", "c"), "PUSH")
    expect(cameFromLabel(at("/artist/Burial", "c"))).toBe("Untrue")
    noteNavigation(at("/artist/Burial", "c"), at("/artist/Burial", "d"), "REPLACE")
    expect(cameFromLabel(at("/artist/Burial", "d"))).toBe("Untrue")
    // Back doesn't overwrite what an entry came from.
    noteNavigation(at("/artist/Burial", "d"), at("/album/Burial/Untrue", "b"), "BACK")
    expect(cameFromLabel(at("/album/Burial/Untrue", "b"))).toBe("Search")
    // Opened straight from a link: nothing to go back to, so the page names its section.
    expect(cameFromLabel(at("/artist/Four Tet", "z"))).toBeNull()
  })

  test("a page that names itself is named by its title, not its section", () => {
    forgetNavigation()
    nameForBack(at("/playlists/pl-1", "p"), "Night drive")
    noteNavigation(at("/playlists/pl-1", "p"), at("/playlists/pl-1/missing", "m"), "PUSH")
    expect(cameFromLabel(at("/playlists/pl-1/missing", "m"))).toBe("Night drive")
    // Without a name, the section.
    noteNavigation(at("/playlists", "l"), at("/playlists/pl-2", "q"), "PUSH")
    expect(cameFromLabel(at("/playlists/pl-2", "q"))).toBe("Playlists")
  })
})
