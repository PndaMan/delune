import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

/**
 * Round 9 C (docs/ui-rounds/round-9/area-c.md): settings save as they change, with a quiet tick and
 * an inline reason with Try again on failure; reversible removals in Soulseek, People and Library
 * act at once with Undo instead of asking first.
 */
const repo = join(import.meta.dir, "../..")
const read = (path: string) => readFileSync(join(repo, path), "utf8")

describe("settings save as they change", () => {
  test("no Save buttons on settings that save themselves", () => {
    for (const path of [
      "web/src/components/alerts-panel.tsx",
      "web/src/components/naming-editor.tsx",
      "web/src/pages/settings-page.tsx",
      "ios/Delune/Screens/Settings/ServerAddressSettings.swift",
    ]) {
      const text = read(path)
      expect({ path, save: /\bSave\s*<\/Button>|Text\("Save"\)|\} Save\b/.test(text) }).toEqual({ path, save: false })
    }
    // The notifications page on iPhone saves its fields too.
    const account = read("ios/Delune/Screens/Settings/AccountSettings.swift")
    const notifications = account.slice(account.indexOf("struct NotificationSettings"), account.indexOf("// MARK: - Appearance"))
    expect(notifications).not.toContain('Text("Save")')
    expect(notifications).toContain("CommitTextField")
  })

  test("a failed save says why with Try again, on both platforms", () => {
    const web = read("web/src/components/save-state.tsx")
    expect(web).toContain('role="alert"')
    expect(web).toContain("Try again")
    const autosave = read("web/src/lib/autosave.ts")
    // Quiet: the global error toast is skipped, the line under the control says it.
    expect(autosave).toContain("meta: { quiet: true }")
    // The old value comes back when the server says no.
    expect(autosave).toContain("context.before")
    const ios = read("ios/Delune/UI/Components/SaveState.swift")
    expect(ios).toContain("struct SaveErrorRow")
    expect(ios).toContain('"Try again"')
    // No "Saved" banners: a tick of 150 ms fade at most.
    expect(web).not.toMatch(/toast\(["']Saved/)
    expect(ios).not.toContain('show("Saved')
  })
})

describe("Undo instead of asking", () => {
  test("web: conversations, people, never-played albums, follows and blocks don't ask first", () => {
    expect(read("web/src/pages/messages-page.tsx")).not.toContain("ConfirmStrip")
    expect(read("web/src/pages/messages-page.tsx")).toContain("useUndoableRemoval")
    expect(read("web/src/components/unplayed-panel.tsx")).not.toContain("ConfirmStrip")
    const settings = read("web/src/pages/settings-page.tsx")
    expect(settings).not.toContain("from Navidrome?`")
    expect(settings).toContain("useUndoableRemoval")
    const follow = read("web/src/components/follow-button.tsx")
    expect(follow).not.toContain("Tap to unfollow")
    expect(read("web/src/lib/automation.ts")).toContain("undoableRemoval")
    const uploads = read("web/src/pages/uploads-page.tsx")
    expect(uploads).toContain("undoable({")
    expect(uploads).not.toContain("setAsking")
  })

  test("iOS: the same, through Removals and Toasts", () => {
    for (const path of [
      "ios/Delune/Screens/Soulseek/ConversationView.swift",
      "ios/Delune/Screens/Soulseek/ChatRows.swift",
      "ios/Delune/Screens/Settings/UnplayedSettings.swift",
      "ios/Delune/Screens/Soulseek/SoulseekScreen.swift",
    ]) {
      expect({ path, asks: read(path).includes(".confirmationDialog(") }).toEqual({ path, asks: false })
    }
    expect(read("ios/Delune/Screens/Settings/PeopleSettings.swift")).not.toContain("from Navidrome?")
    expect(read("ios/Delune/Screens/Settings/PeopleSettings.swift")).toContain("runWithUndo")
    expect(read("ios/Delune/Screens/Soulseek/SoulseekModel.swift")).toContain("runWithUndo")
    expect(read("ios/Delune/Screens/Soulseek/UploadsModel.swift")).toContain("Toasts.shared.undoable")
  })
})
