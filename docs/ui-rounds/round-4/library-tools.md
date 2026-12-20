# Round 4: Library tools (2026-12-20)

Graded from code first (loading, empty, error, offline, partial), then web shots at 390×844 and
1440 with a mocked API at 150 ms, and the iPhone `library-tags` and `file-naming` demo screens from CI.
Benchmark: Helmarr's settings, label on the left, value on the right, the result shown instead of explained.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Library and imports (File naming) | 6→8 | 6→8 | 6→8 | 6→8 | 7 | 7→8 | 6 | 7→8 | template first, then two result paths; no level chips, no bracket hint, no token pills, no boxed folder tree, no save-bar sentence; presets, track numbers, discs, spaces and / : ? are label/value rows; "Add a field" and "Match my library" are rows |
| iOS Tags and covers | 7→8 | 6→8 | 6→7 | 6→8 | 5→7 | 6→8 | 7 | 6→7 | "Fix all" in the toolbar, no "N albums" line; ⋯ per album and a Fix swipe instead of a Fix button on every row; bigger covers, a missing cover gets a + badge instead of a blank tile and an arrow; a failed fix now shows (it was silent) |

Left alone, open PR #106 edits them: iOS Library hub, iOS Storage, web Storage (`storage-panel.tsx`).
iOS Duplicates is already 7 from round 3b.

### Changelog

- Web File naming: read `naming-editor.tsx` (NamingEditor, Row, Preview). The shared `Choice`
  dropdown replaces the segmented pickers. Save bar says Discard and Save only; errors still show there.
- iOS Tags and covers: read `LibraryHealthSettings.swift` (TagsSettings). Same toolbar and ⋯ pattern
  as Duplicates.

### Worst left

Web Account sources (arrow buttons on every row), iOS Library hub and Storage (waiting on #106),
web Tags and covers (count line and a Fix button per row, unlike iPhone now).
