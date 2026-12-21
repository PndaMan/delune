import { describe, expect, test } from "bun:test"
import { readdirSync, readFileSync, statSync } from "node:fs"
import { join, relative } from "node:path"

/**
 * Colour comes from the tokens (docs/ui-rounds/round-7/colour-tokens.md): web uses the theme colours in
 * index.css, iOS the `Palette` in UI/Theme. Text is a solid ink, never an opacity of one
 * (`text-muted-foreground/60`, `.ink.opacity(0.85)`), and components carry no raw colours (`#1da0c3`,
 * `text-yellow-400`, `Color(red:)`, `.orange`).
 *
 * A line may opt out with a `colour: <reason>` comment when the colour is data (a theme swatch) or not
 * text (a skeleton). BASELINE lists files other open PRs were editing when the tokens landed; counts may
 * only go down, and a file at zero loses its line.
 */
const BASELINE: Record<string, number> = {
  "ios/Delune/Screens/Diary/Stars.swift": 1,
  "ios/Delune/Screens/Downloads/LibraryKit.swift": 1,
  "ios/Delune/Screens/Search/PlaylistImportView.swift": 2,
  "ios/Delune/Screens/Settings/LibraryHealthSettings.swift": 2,
  "web/src/components/hunts-section.tsx": 1,
  "web/src/components/requests-section.tsx": 1,
  "web/src/pages/downloads-page.tsx": 1,
  "web/src/pages/search-page.tsx": 1,
  "web/src/pages/settings-page.tsx": 3,
}

const repo = join(import.meta.dir, "../..")

function files(dir: string, ext: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return files(path, ext)
    return path.endsWith(ext) ? [path] : []
  })
}

const PALETTE = "red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose|slate|gray|zinc|neutral|stone"
const WEB = [
  /** An opacity on a text colour: `text-muted-foreground/70`, `placeholder:text-foreground/50`. */
  /(?<![\w-])text-[a-z][\w-]*\/\d+/g,
  /** Raw colours in a component: hex, rgb()/hsl(), or Tailwind's own palette. */
  /(?<![\w&])#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3})(?![\w-])/g,
  /\b(?:rgba?|hsla?|oklch)\(/g,
  new RegExp(`(?<![\\w-])(?:text|bg|border|fill|stroke|ring|outline|decoration|from|via|to)-(?:${PALETTE})-\\d{2,3}\\b`, "g"),
]
const IOS = [
  /** An opacity on a colour used for text or glyphs. */
  /foregroundStyle\(.*\.opacity\(/g,
  /** Raw colours outside UI/Theme. */
  /\b(?:UI)?Color\((?:hex|red|white|hue):/g,
  /(?<![\w.])\.(?:red|orange|yellow|green|mint|teal|cyan|blue|indigo|purple|pink|brown|gray)\b(?!\s*[:=(])/g,
]

const optedOut = (line: string) => /\/\/ colour: \w/.test(line) || /\{\/\* colour: \w/.test(line)

function misses(): Record<string, number> {
  const found: Record<string, number> = {}
  const count = (path: string, patterns: RegExp[]) => {
    const lines = readFileSync(path, "utf8").split("\n").filter((line) => !optedOut(line))
    const n = lines.reduce((sum, line) => sum + patterns.reduce((s, p) => s + (line.match(p)?.length ?? 0), 0), 0)
    if (n > 0) found[relative(repo, path)] = n
  }
  for (const path of files(join(repo, "web/src"), ".tsx")) count(path, WEB)
  for (const dir of ["ios/Delune/Screens", "ios/Delune/UI"]) {
    for (const path of files(join(repo, dir), ".swift")) {
      if (path.includes("/UI/Theme/") || path.includes("/Screens/Gallery/")) continue
      count(path, IOS)
    }
  }
  return found
}

describe("colour tokens", () => {
  test("no opacity text or raw colours on web or iOS", () => {
    const over = Object.entries(misses())
      .filter(([path, n]) => n > (BASELINE[path] ?? 0))
      .map(([path, n]) => `${path}: ${n} (allowed ${BASELINE[path] ?? 0}); use a solid ink or a colour token`)
    expect(over).toEqual([])
  })

  test("the baseline only shrinks", () => {
    const now = misses()
    const stale = Object.entries(BASELINE)
      .filter(([path, n]) => (now[path] ?? 0) < n)
      .map(([path, n]) => `${path}: now ${now[path] ?? 0}, baseline ${n}; lower it`)
    expect(stale).toEqual([])
  })
})
