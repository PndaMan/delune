import { describe, expect, test } from "bun:test"
import { readdirSync, readFileSync, statSync } from "node:fs"
import { join, relative } from "node:path"

/**
 * Round 11 (docs/ui-rounds/round-11/ios.md): the same thing looks and behaves the same on every iPhone
 * screen. One way to close a sheet, one ⋯, one symbol per action, filled media symbols, the same verb for
 * the same action, and settings that save as they change.
 *
 * PENDING lists files an open PR was editing when this landed; they're held to the rules once it merges.
 */
const PENDING = new Set<string>()

const repo = join(import.meta.dir, "../..")

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return files(path)
    return path.endsWith(".swift") ? [path] : []
  })
}

const swift = files(join(repo, "ios/Delune"))
  .filter((path) => !path.includes("/Screens/Gallery/"))
  .map((path) => ({ path: relative(repo, path), text: readFileSync(path, "utf8") }))
const held = swift.filter(({ path }) => !PENDING.has(path))

describe("iOS consistency", () => {
  test("every sheet closes with the shared x at its top left", () => {
    const own = held
      .filter(({ path }) => !path.endsWith("UI/Components/GlassSheet.swift"))
      .filter(({ text }) => /Button\("Close", systemImage: "xmark"/.test(text) || /struct SheetHeader\b|SheetHeader\(/.test(text))
      .map(({ path }) => path)
    expect(own).toEqual([])
    const sheet = readFileSync(join(repo, "ios/Delune/UI/Components/GlassSheet.swift"), "utf8")
    expect(sheet).toContain('Button("Close", systemImage: "xmark", role: .close)')
    expect(sheet).toContain("ToolbarItem(placement: .topBarLeading) { SheetCloseButton() }")
  })

  test("pushed pages name themselves one way", () => {
    expect(held.filter(({ text }) => text.includes(".backTitle(")).map(({ path }) => path)).toEqual([])
    expect(swift.filter(({ text }) => text.includes("struct DetailPageModifier")).map(({ path }) => path)).toEqual([
      "ios/Delune/UI/Components/DetailPage.swift",
    ])
  })

  test("the same action has the same symbol everywhere", () => {
    // Remove takes trash when files go, minus.circle when it only leaves a list.
    const allowed: Record<string, string[]> = { Remove: ["minus.circle", "trash"] }
    const symbols = new Map<string, Set<string>>()
    for (const { text } of held) {
      for (const m of text.matchAll(/(?:Label|Button)\("([^"\\]+)", systemImage: "([^"]+)"/g)) {
        if (!symbols.has(m[1])) symbols.set(m[1], new Set())
        symbols.get(m[1])!.add(m[2])
      }
    }
    const mixed = [...symbols]
      .filter(([title, set]) => set.size > 1 && ![...set].every((s) => allowed[title]?.includes(s)))
      .map(([title, set]) => `${title}: ${[...set].join(", ")}`)
    expect(mixed).toEqual([])
  })

  test("play, pause and resume use the filled symbols", () => {
    const outline = held
      .filter(({ text }) => /(?:systemImage|systemName): "(?:play|pause)"/.test(text) || /\? "pause" : "play"/.test(text))
      .map(({ path }) => path)
    expect(outline).toEqual([])
  })

  test("one ⋯: MoreMenu in the bar, RowMoreMenu on a row", () => {
    const own = held
      .filter(({ path }) => !path.endsWith("UI/Components/TopBar.swift"))
      .filter(({ text }) => /Image\(systemName: "ellipsis"\)\s*\n\s*\}\s*\n\s*\.accessibilityLabel\("More/.test(text))
      .map(({ path }) => path)
    expect(own).toEqual([])
  })

  test("the same verb for the same action", () => {
    expect(held.filter(({ text }) => /Button\("Retry"/.test(text)).map(({ path }) => path)).toEqual([])
  })

  test("leading swipes are the row's positive action, in the accent", () => {
    const off = held
      .filter(({ text }) => /\.swipeActions\(edge: \.leading[^{]*\{(?:(?!\.swipeActions)[\s\S]){0,400}?\.tint\(\.statusGood\)/.test(text))
      .map(({ path }) => path)
    expect(off).toEqual([])
  })

  test("File naming saves as it changes", () => {
    const naming = readFileSync(join(repo, "ios/Delune/Screens/Settings/NamingSettingsView.swift"), "utf8")
    expect(naming).not.toContain('Text("Save")')
    expect(naming).not.toContain('"Discard"')
    expect(naming).toContain("SaveErrorRow")
    expect(naming).toContain("SavedTick")
  })

  test("the pending list only shrinks", () => {
    const stale = [...PENDING].filter((path) => !swift.some((file) => file.path === path))
    expect(stale).toEqual([])
  })
})

describe("settings outline", () => {
  test("Profile on the iPhone has the web's settings sections, in the same order", async () => {
    const { SETTINGS_SECTIONS } = await import("@/lib/settings-outline")
    const outline = readFileSync(join(repo, "ios/Delune/Screens/Settings/SettingsOutline.swift"), "utf8")
    const cases = outline.match(/case (you, [a-z, ]+)\n/)?.[1].split(", ")
    expect(cases).toEqual(SETTINGS_SECTIONS.map((s) => s.id))
    for (const s of SETTINGS_SECTIONS) expect(outline).toContain(`case .${s.id}: "${s.title}"`)
  })
})
