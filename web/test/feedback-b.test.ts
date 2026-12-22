import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

/**
 * Round 9, area B (docs/ui-rounds/round-9/area-b.md): Downloads, hunts, the wishlist, requests and
 * playlists take things back with Undo instead of asking first, and their screens load as skeletons.
 * Only what Undo can't cover still asks: a saved playlist's Navidrome copy.
 */
const repo = join(import.meta.dir, "../..")
const read = (path: string) => readFileSync(join(repo, path), "utf8")

describe("area B feedback", () => {
  test("reversible removals go at once with Undo, no confirmation", () => {
    for (const path of ["web/src/pages/downloads-page.tsx", "web/src/components/hunts-section.tsx"]) {
      expect([path, read(path).includes("ConfirmStrip")]).toEqual([path, false])
    }
    expect(read("web/src/lib/downloads.ts")).toContain("export function useUndoableClear")
    for (const path of ["web/src/lib/hunts.ts", "web/src/lib/wishlist.ts", "web/src/lib/requests.ts"]) {
      expect([path, read(path).includes("useUndoableRemoval(")]).toEqual([path, true])
    }
    expect(read("web/src/lib/playlists.ts")).toContain("export function useUndoableRemovePlaylist")

    const downloads = read("ios/Delune/Screens/Downloads/DownloadsView.swift")
    expect(downloads).not.toContain("confirmationDialog")
    expect(downloads).toContain("removeWithUndo(job)")
    expect(downloads).toContain("clearWithUndo(")
    expect(read("ios/Delune/Screens/Downloads/HuntViews.swift")).not.toContain("confirmationDialog")
    expect(read("ios/Delune/Screens/Downloads/HuntsModel.swift")).toContain("func stopWithUndo(")
    expect(read("ios/Delune/Screens/Downloads/WishlistModel.swift")).toContain("func removeWithUndo(")
    expect(read("ios/Delune/Screens/Downloads/Requests.swift")).toContain("runWithUndo(")
    expect(read("ios/Delune/Screens/Playlists/PlaylistsModel.swift")).toContain("func removeWithUndo(")
  })

  test("toggles are optimistic: Pause, Resume, a wish's pause and Approve flip at once", () => {
    const downloads = read("web/src/lib/downloads.ts")
    const toggle = downloads.slice(downloads.indexOf("export function useToggleDownload"))
    expect(toggle).toContain("onMutate")
    const wishlist = read("web/src/lib/wishlist.ts")
    expect(wishlist.slice(wishlist.indexOf("export function useUpdateWishlist"))).toContain("onMutate")
    expect(read("ios/Delune/Screens/Downloads/DownloadsModel.swift")).toContain("private func flip(")
    const requests = read("ios/Delune/Screens/Downloads/Requests.swift")
    expect(requests).not.toContain("deciding")
  })

  test("area B screens load as skeletons, not grey blocks", () => {
    for (const path of [
      "web/src/pages/downloads-page.tsx",
      "web/src/pages/history-page.tsx",
      "web/src/pages/playlists-page.tsx",
      "web/src/components/wishlist-sheet.tsx",
      "web/src/components/playlist-import.tsx",
    ]) {
      const text = read(path)
      expect([path, text.includes("SkeletonRows"), /animate-pulse rounded/.test(text)]).toEqual([path, true, false])
    }
  })
})
