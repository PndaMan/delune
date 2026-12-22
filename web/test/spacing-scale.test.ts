import { describe, expect, test } from "bun:test"
import { readdirSync, readFileSync, statSync } from "node:fs"
import { join, relative } from "node:path"

/**
 * Spacing comes from one 4 pt scale (docs/ui-rounds/round-8/spacing-scale.md): web uses Tailwind's whole
 * steps (1 = 4 px) and the named roles in index.css (`px-page`, `gap-section`, `size-hit`), iOS uses
 * `Spacing`. Rejected: half steps other than 0.5 (`gap-1.5`, `py-2.5`), arbitrary lengths in spacing
 * utilities (`pl-[4.5rem]`, `gap-[2px]`), and raw numbers in iOS `spacing:`, `.padding` and `EdgeInsets`.
 * Safe-area and CSS-variable values (`pb-[max(1rem,env(safe-area-inset-bottom))]`) and percentages are fine.
 *
 * A line may opt out with a `spacing: <reason>` comment when the number is drawn, not spacing (an optical
 * overlap). BASELINE lists files other open PRs were editing when the scale landed; counts may only go
 * down, and a file at zero loses its line.
 */
const BASELINE: Record<string, number> = {
  "ios/Delune/Screens/Explore/WatchViews.swift": 14,
  "ios/Delune/Screens/Library/SplitAlbumsView.swift": 5,
  "ios/Delune/Screens/Settings/AdminSettings.swift": 26,
  "ios/Delune/Screens/Settings/LibraryCheck.swift": 6,
  "ios/Delune/Screens/Settings/LibraryHealthSettings.swift": 14,
  "ios/Delune/Screens/Settings/SettingsKit.swift": 6,
  "ios/Delune/Screens/Settings/UnplayedSettings.swift": 2,
  "web/src/components/app-shell.tsx": 2,
  "web/src/components/best-copy.tsx": 2,
  "web/src/components/hunts-section.tsx": 10,
  "web/src/components/library-health-panel.tsx": 5,
  "web/src/components/library-tags-panel.tsx": 2,
  "web/src/components/split-albums-panel.tsx": 1,
  "web/src/components/storage-panel.tsx": 4,
  "web/src/components/unplayed-panel.tsx": 1,
  "web/src/components/watch-rows.tsx": 1,
}

const repo = join(import.meta.dir, "../..")

function files(dir: string, ext: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return files(path, ext)
    return path.endsWith(ext) ? [path] : []
  })
}

const UTIL = "(?:p|px|py|pt|pb|pl|pr|ps|pe|m|mx|my|mt|mb|ml|mr|ms|me|gap|gap-x|gap-y|space-x|space-y|scroll-m[trblxy]?|scroll-p[trblxy]?)"
const WEB = [
  /** Half steps: `gap-1.5`, `-mt-2.5`. 0.5 (2 px) is the hairline step and stays. */
  new RegExp(`(?<![\\w.\\[/])-?${UTIL}-(?:[1-9]\\d*)\\.5(?![\\w.])`, "g"),
  /** Arbitrary lengths: `pl-[4.5rem]`, `pt-[72px]`, unless they follow a safe area or a variable. */
  new RegExp(`(?<![\\w.\\[/])-?${UTIL}-\\[(?![^\\]]*(?:env|var|--spacing)\\()[^\\]]*\\d(?:px|rem|em)[^\\]]*\\]`, "g"),
]
const IOS = [
  /** `HStack(spacing: 6)`; 0 is fine. */
  /\bspacing: *-?(?:[1-9]\d*(?:\.\d+)?|0\.\d+)\b/g,
  /** `.padding(10)`, `.padding(.vertical, 6)`, `.padding([.top, .leading], 4)`. */
  /\.padding\((?:\.\w+, *|\[[^\]]*\], *)?-?\d+(?:\.\d+)?\)/g,
  /** `EdgeInsets(top: 4, …)` with a raw number other than 0. */
  /EdgeInsets\((?=[^)]*: *-?(?:[1-9]|0\.\d))[^)]*\)/g,
]

const optedOut = (line: string) => /\/\/ spacing: \w/.test(line) || /\{\/\* spacing: \w/.test(line)

function misses(): Record<string, number> {
  const found: Record<string, number> = {}
  const count = (path: string, patterns: RegExp[]) => {
    const lines = readFileSync(path, "utf8").split("\n").filter((line) => !optedOut(line))
    const n = lines.reduce((sum, line) => sum + patterns.reduce((s, p) => s + (line.match(p)?.length ?? 0), 0), 0)
    if (n > 0) found[relative(repo, path)] = n
  }
  for (const path of files(join(repo, "web/src"), ".tsx")) count(path, WEB)
  for (const path of files(join(repo, "ios/Delune"), ".swift")) {
    if (path.includes("/Screens/Gallery/") || path.endsWith("/Theme/Metrics.swift")) continue
    count(path, IOS)
  }
  return found
}

describe("spacing scale", () => {
  test("the named roles match on web and iOS", () => {
    const css = readFileSync(join(repo, "web/src/index.css"), "utf8")
    const metrics = readFileSync(join(repo, "ios/Delune/UI/Theme/Metrics.swift"), "utf8")
    const swift = metrics.slice(metrics.indexOf("enum Spacing {"), metrics.indexOf("\n}", metrics.indexOf("enum Spacing {")))
    const web = (name: string) => Number(css.match(new RegExp(`--spacing-${name}:\\s*([\\d.]+)rem`))?.[1]) * 16
    const ios = (name: string) => {
      const value = swift.match(new RegExp(`static let ${name}: CGFloat = (\\w+)`))?.[1] ?? ""
      return /^\d/.test(value) ? Number(value) : Number(swift.match(new RegExp(`static let ${value}: CGFloat = (\\d+)`))?.[1])
    }
    const pairs: [string, string, number][] = [
      ["page", "page", 20],
      ["section", "section", 40],
      ["group", "group", 24],
      ["row", "rowPadding", 12],
      ["inline", "inline", 12],
      ["hair", "hair", 2],
      ["hit", "hit", 44],
    ]
    expect(pairs.map(([w, i]) => [w, web(w), ios(i)])).toEqual(pairs.map(([w, , pt]) => [w, pt, pt]))
  })

  test("touch screens get 44 px tap areas on web", () => {
    const css = readFileSync(join(repo, "web/src/index.css"), "utf8")
    const coarse = css.slice(css.indexOf("/* Tap areas"))
    expect(coarse).toContain("@media (pointer: coarse)")
    expect(coarse).toMatch(/min-width: var\(--spacing-hit\)|max\(100%, var\(--spacing-hit\)\)/)
  })

  test("no new off-scale spacing on web or iOS", () => {
    const over = Object.entries(misses())
      .filter(([path, n]) => n > (BASELINE[path] ?? 0))
      .map(([path, n]) => `${path}: ${n} (allowed ${BASELINE[path] ?? 0}); use a whole Tailwind step or a Spacing token`)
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
