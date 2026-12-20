import { describe, expect, test } from "bun:test"
import { readdirSync, readFileSync, statSync } from "node:fs"
import { join, relative } from "node:path"

/**
 * One type scale per platform (docs/ui-rounds/round-6/type-scale.md): web uses the `type-*` roles in
 * index.css, iOS uses `TypeRole`. Raw sizes like `text-[13.5px]` or `.plex(size: 14.5)` are rejected.
 *
 * BASELINE lists files other open PRs were editing when the scale landed, with the raw sizes they still
 * had. Counts may only go down; when a file reaches zero, delete its line.
 */
const BASELINE: Record<string, number> = {
  "ios/Delune/Screens/Diary/DiaryConflictsView.swift": 1,
  "ios/Delune/Screens/Diary/DiaryView.swift": 2,
  "ios/Delune/Screens/Downloads/DownloadsView.swift": 3,
  "ios/Delune/Screens/Downloads/HuntViews.swift": 4,
  "ios/Delune/Screens/Downloads/WishlistView.swift": 1,
  "ios/Delune/Screens/Explore/ExploreView.swift": 9,
  "ios/Delune/Screens/Explore/ShelfViews.swift": 4,
  "ios/Delune/Screens/Explore/WatchViews.swift": 13,
  "ios/Delune/Screens/Search/PlaylistImportView.swift": 7,
  "ios/Delune/Screens/Search/SearchHome.swift": 6,
  "ios/Delune/Screens/Search/SearchResults.swift": 11,
  "ios/Delune/Screens/Settings/LibraryCheck.swift": 1,
  "ios/Delune/Screens/Settings/LibraryHealthSettings.swift": 7,
  "ios/Delune/Screens/Settings/SettingsKit.swift": 2,
  "ios/Delune/Screens/Settings/SettingsView.swift": 1,
  "web/src/components/hunts-section.tsx": 10,
  "web/src/components/library-health-panel.tsx": 14,
  "web/src/components/library-tags-panel.tsx": 5,
  "web/src/components/playlist-import.tsx": 10,
  "web/src/components/requests-section.tsx": 7,
  "web/src/components/storage-panel.tsx": 12,
  "web/src/components/watch-rows.tsx": 20,
  "web/src/pages/diary-page.tsx": 16,
  "web/src/pages/downloads-page.tsx": 8,
  "web/src/pages/radar-page.tsx": 4,
  "web/src/pages/settings-page.tsx": 64,
}

const repo = join(import.meta.dir, "../..")

function files(dir: string, ext: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return files(path, ext)
    return path.endsWith(ext) ? [path] : []
  })
}

/** Raw web sizes: arbitrary `text-[…]` lengths and Tailwind's named `text-sm` steps. */
const WEB_RAW = /(?<![\w-])text-(?:\[(?:clamp\(|[\d.]+(?:px|rem|em)\])|(?:xs|sm|base|lg|[2-9]?xl)(?![\w-]))/g
/** Raw iOS sizes, unless the line says the type is drawn to fit a fixed shape. */
const IOS_RAW = /\.(?:plex|system)\(size:/g

function rawSizes(): Record<string, number> {
  const found: Record<string, number> = {}
  const count = (path: string, pattern: RegExp, skipLine?: (line: string) => boolean) => {
    const lines = readFileSync(path, "utf8").split("\n").filter((line) => !skipLine?.(line))
    const n = lines.reduce((sum, line) => sum + (line.match(pattern)?.length ?? 0), 0)
    if (n > 0) found[relative(repo, path)] = n
  }
  for (const path of files(join(repo, "web/src"), ".tsx")) count(path, WEB_RAW)
  for (const path of files(join(repo, "web/src"), ".ts")) count(path, WEB_RAW)
  for (const path of files(join(repo, "ios/Delune"), ".swift")) {
    if (path.endsWith("Typography.swift")) continue
    count(path, IOS_RAW, (line) => line.includes("// type-scale: fixed"))
  }
  return found
}

describe("type scale", () => {
  test("no new raw text sizes on web or iOS", () => {
    const over = Object.entries(rawSizes())
      .filter(([path, n]) => n > (BASELINE[path] ?? 0))
      .map(([path, n]) => `${path}: ${n} raw sizes (allowed ${BASELINE[path] ?? 0}); use a type-* role or TypeRole`)
    expect(over).toEqual([])
  })

  test("the baseline only shrinks", () => {
    const now = rawSizes()
    const stale = Object.entries(BASELINE)
      .filter(([path, n]) => (now[path] ?? 0) < n)
      .map(([path, n]) => `${path}: now ${now[path] ?? 0}, baseline ${n}; lower it`)
    expect(stale).toEqual([])
  })
})
