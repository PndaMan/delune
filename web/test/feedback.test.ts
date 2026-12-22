import { describe, expect, test } from "bun:test"
import { readdirSync, readFileSync, statSync } from "node:fs"
import { join, relative } from "node:path"

/**
 * Feedback comes from shared pieces (docs/ui-rounds/round-9/feedback.md):
 * - a screen that loads shows skeletons in its final layout, never a spinner. Spinners are only for
 *   the control that waits, and only through `<Spinner />` (web) or `InlineSpinner` (iOS). Rejected:
 *   a bare `animate-spin` on web, a bare `ProgressView()` on iOS (a determinate `ProgressView(value:)`
 *   is a progress bar and fine);
 * - iOS haptics go through `Haptics` (success, warning, error, selection, impact) or `.sensoryFeedback`
 *   with one of those; no feedback generators anywhere else;
 * - reversible removals offer Undo in a toast on both platforms; every button style has a pressed and a
 *   disabled look.
 *
 * BASELINE lists files other open PRs were editing when this landed, with the count they still have.
 * Counts may only go down; delete a line at zero.
 */
const BASELINE: Record<string, number> = {
  "ios/Delune/Screens/Downloads/Requests.swift": 1,
  "ios/Delune/Screens/Explore/WatchViews.swift": 1,
  "ios/Delune/Screens/Identify/IdentifyView.swift": 1,
  "ios/Delune/Screens/Library/SplitAlbumsView.swift": 1,
  "ios/Delune/Screens/Pairing/PairingView.swift": 1,
  "ios/Delune/Screens/Settings/AccountSettings.swift": 1,
  "ios/Delune/Screens/Settings/AdminSettings.swift": 2,
  "ios/Delune/Screens/Settings/LibraryCheck.swift": 1,
  "ios/Delune/Screens/Settings/LibraryHealthSettings.swift": 2,
  "ios/Delune/Screens/Settings/ServerAddressSettings.swift": 1,
  "ios/Delune/Screens/Settings/SettingsView.swift": 1,
  "ios/Delune/Screens/Soulseek/SoulseekUserView.swift": 2,
  "web/src/components/alerts-panel.tsx": 3,
  "web/src/components/bandcamp.tsx": 3,
  "web/src/components/best-copy.tsx": 2,
  "web/src/components/connections-form.tsx": 3,
  "web/src/components/diagnostics-panel.tsx": 2,
  "web/src/components/external-source.tsx": 2,
  "web/src/components/hunts-section.tsx": 1,
  "web/src/components/lastfm-link.tsx": 1,
  "web/src/components/library-health-panel.tsx": 2,
  "web/src/components/library-tags-panel.tsx": 3,
  "web/src/components/listenbrainz-link.tsx": 1,
  "web/src/components/naming-editor.tsx": 2,
  "web/src/components/services-panel.tsx": 2,
  "web/src/components/sharing-settings.tsx": 2,
  "web/src/components/split-albums-panel.tsx": 2,
  "web/src/components/watch-rows.tsx": 1,
  "web/src/pages/rooms-page.tsx": 2,
  "web/src/pages/settings-page.tsx": 2,
  "web/src/pages/shelf-page.tsx": 1,
  "web/src/pages/soulseek-page.tsx": 1,
  "web/src/pages/stats-page.tsx": 1,
  "web/src/pages/user-page.tsx": 3,
}

const repo = join(import.meta.dir, "../..")
const read = (path: string) => readFileSync(join(repo, path), "utf8")

function files(dir: string, ext: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return files(path, ext)
    return path.endsWith(ext) ? [path] : []
  })
}

const swift = () =>
  files(join(repo, "ios/Delune"), ".swift").filter((path) => !path.includes("/Screens/Gallery/"))

/** Bare spinners, and on iOS the old haptic name, per file. */
function misses(): Record<string, number> {
  const found: Record<string, number> = {}
  const add = (path: string, n: number) => {
    if (n > 0) found[relative(repo, path)] = (found[relative(repo, path)] ?? 0) + n
  }
  for (const path of files(join(repo, "web/src"), ".tsx")) {
    if (path.endsWith("/components/ui/spinner.tsx")) continue
    add(path, readFileSync(path, "utf8").match(/\banimate-spin\b/g)?.length ?? 0)
  }
  for (const path of swift()) {
    if (path.endsWith("/UI/Components/Skeleton.swift")) continue
    const text = readFileSync(path, "utf8")
    add(path, text.match(/\bProgressView\(\)/g)?.length ?? 0)
    // `Haptics.light()` is the old name for `Haptics.impact()`.
    add(path, text.match(/\bHaptics\.light\(\)/g)?.length ?? 0)
  }
  return found
}

describe("feedback", () => {
  test("no new bare spinners: skeletons for screens, Spinner or InlineSpinner inside controls", () => {
    const over = Object.entries(misses())
      .filter(([path, n]) => n > (BASELINE[path] ?? 0))
      .map(
        ([path, n]) =>
          `${path}: ${n} (allowed ${BASELINE[path] ?? 0}); a screen shows skeletons (SkeletonRows, LoadingState), a button <Spinner /> or InlineSpinner`,
      )
    expect(over).toEqual([])
  })

  test("the baseline only shrinks", () => {
    const now = misses()
    const stale = Object.entries(BASELINE)
      .filter(([path, n]) => (now[path] ?? 0) < n)
      .map(([path, n]) => `${path}: now ${now[path] ?? 0}, baseline ${n}; lower it`)
    expect(stale).toEqual([])
  })

  test("loading states are skeletons on both platforms", () => {
    const web = read("web/src/components/empty-state.tsx")
    const loading = web.slice(web.indexOf("export function LoadingState"))
    expect(loading).toContain("SkeletonRows")
    expect(loading).not.toContain("<Moon")
    const ios = read("ios/Delune/UI/Components/StateViews.swift")
    const iosLoading = ios.slice(ios.indexOf("struct LoadingState"), ios.indexOf("struct ErrorState"))
    expect(iosLoading).toContain("SkeletonRows")
    expect(iosLoading).not.toContain("MoonView")
    const skeleton = read("web/src/components/ui/skeleton.tsx")
    for (const name of ["SkeletonRows", "SkeletonTiles", "SkeletonHeader"]) {
      expect(skeleton).toContain(`function ${name}`)
      expect(read("ios/Delune/UI/Components/Skeleton.swift")).toContain(`struct ${name}`)
    }
    // Placeholders hold still under Reduce Motion.
    expect(skeleton).toContain("motion-reduce:animate-none")
    expect(read("ios/Delune/UI/Components/Skeleton.swift")).toContain("accessibilityReduceMotion")
  })

  test("haptics use the five system meanings, through Haptics", () => {
    const api = read("ios/Delune/UI/Haptics.swift")
    const defined = [...api.matchAll(/static func (\w+)\(/g)].map((m) => m[1]).sort()
    expect(defined).toEqual(["error", "impact", "light", "selection", "success", "warning"])
    const allowed = new Set(["success", "warning", "error", "selection", "impact", "light"])
    const wrong: string[] = []
    for (const path of swift()) {
      if (path.endsWith("/UI/Haptics.swift")) continue
      const text = readFileSync(path, "utf8")
      const rel = relative(repo, path)
      if (/UI(?:Impact|Notification|Selection)FeedbackGenerator/.test(text)) wrong.push(`${rel}: a feedback generator outside Haptics`)
      for (const m of text.matchAll(/\bHaptics\.(\w+)\(/g)) if (!allowed.has(m[1])) wrong.push(`${rel}: Haptics.${m[1]}`)
      for (const m of text.matchAll(/\.sensoryFeedback\(\s*\.(\w+)/g)) {
        if (!allowed.has(m[1])) wrong.push(`${rel}: .sensoryFeedback(.${m[1]})`)
      }
    }
    expect(wrong).toEqual([])
  })

  test("removals offer Undo in a toast on both platforms", () => {
    const toast = read("web/src/lib/toast.ts")
    expect(toast).toContain("export function undoable")
    expect(toast).toContain('label: "Undo"')
    // The toast's action runs before it closes, or Undo would send the commit it cancels.
    const toaster = read("web/src/components/toaster.tsx")
    expect(toaster.indexOf("t.action?.run()")).toBeLessThan(toaster.indexOf("dismiss(t.id)\n"))
    const ios = read("ios/Delune/UI/Components/Toast.swift")
    expect(ios).toContain("func undoable(")
    expect(ios).toContain('actionTitle: "Undo"')
    expect(read("ios/Delune/App/DeluneApp.swift")).toContain("Toasts.shared.flush()")
    expect(read("ios/Delune/UI/Components/GlassSheet.swift")).toContain(".toastHost()")
  })

  test("every button style has a pressed and a disabled look", () => {
    const button = read("web/src/components/ui/button.tsx")
    const variants = button.slice(button.indexOf("variant: {"), button.indexOf("size: {"))
    const styles = [...variants.matchAll(/^\s+(\w+):\s*\n?\s*"([^"]*)"/gm)]
    expect(styles.map((m) => m[1])).toEqual(["default", "outline", "secondary", "ghost", "destructive", "link"])
    for (const [, name, classes] of styles) expect([name, /(?:^|\s)active:/.test(classes)]).toEqual([name, true])
    expect(button).toContain("disabled:opacity-50")
    expect(button).toContain("aria-disabled:opacity-50")
  })
})
