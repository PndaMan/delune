# Round 3: Settings and People (2026-12-19)

Graded from code first (every branch and state), then web shots at 390×844 and 1440 with a mocked
API at 150 ms. Mean over the area's web screens **6.7 → 6.9**.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Settings | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Appearance | 8 | 7 | 6→7 | 7 | 7 | 6→8 | 7 | 7 | accent pills to colour circles, as on iPhone |
| Web People | 7 | 7→8 | 6 | 7 | 7 | 7→8 | 7 | 7 | "New members" heading over Role and the two limits; approval on its own row |
| Web Person (and read-only) | 7 | 5→7 | 6→7 | 6→7 | 7 | 6→8 | 7 | 6→7 | "Limits" and "Maya can" headings; actions as flat rows; "Albums 2 today" no longer wraps |
| Web Invite, invite done | 7 | 7 | 7 | 7 | 7 | 6→8 | 7 | 7 | title "Invite", then "Nan's in" as on iPhone; "Couldn't copy" |
| Web Reset password | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Server (locked, read-only) | 6→8 | 7 | 7 | 7 | 7 | 6→8 | 7 | 7 | lock glyph instead of "Set by DELUNE_PUBLIC_URL" |
| Web Account sources | 7 | 7 | 7 | 6 | 7 | 7 | 7 | 7 | - |
| Web Library and imports | 3→6 | 5→6 | 4→6 | 6→7 | 6→7 | 5→7 | 6 | 5→6 | six section hints gone; lyrics and cover art as two flat rows; tags unboxed; save errors shown |
| iOS Server settings | 7 | 7 | 7 | 7 | 7 | 7 | 6→8 | 7 | opens on the last addresses while fresh ones load |
| iOS Invite, invite done | 8 | 8 | 8 | 8 | 7 | 8 | 8 | 8 | - |
| iOS Reset password | 8 | 7 | 7 | 8 | 7 | 7 | 8 | 7 | - |

Blocked by open PR #74 (it edits SettingsView, AccountSettings, PeopleSettings, LibraryHealthSettings,
SettingsKit): iOS Settings, Appearance, People, Person, People defaults, Account sources, Library hub,
Tags, Storage and Duplicates. Grades stay as in round 1.

### Changelog

- Web Library and imports: no hint sentence under File naming, Lyrics and artwork, Upgrades, Library
  check, Tags and covers or Storage. Lyrics is one row with a picker (no description under it);
  "Cover art in each track" is a switch row with no caption. Tags and covers sit on flat rows, not a
  card. A failed save of lyrics or cover art now says so (it was silent).
  Read `settings-page.tsx` (LibraryGroup, ImportOptionsPanel, Part), `library-tags-panel.tsx`,
  `storage-panel.tsx`, `library-health-panel.tsx`, `naming-editor.tsx`, `watch-rows.tsx`.
- Web People and Person: headings group the rows the way iPhone does ("New members", "Limits",
  "Maya can"); Reset password, Sign out everywhere and Remove are flat rows with icons, Remove in red.
  Read `settings-page.tsx` (PeopleSettings, PersonDetail, LimitRows), `lib/roles.ts`.
- Web Invite: the sheet is titled "Invite" and becomes "Nan's in" once made. Read `password-dialog.tsx`.
- Web Appearance: accents are circles with a ring on the chosen one. Read `settings-page.tsx`
  (AppearancePicker), `AccountSettings.swift` (AppearanceSettings).
- Web Server: the locked address shows a lock (the env var name on hover). Read `settings-page.tsx`
  (ServerForm).
- iOS Server: shows the cached addresses at once; a fresh copy no longer overwrites what you were
  typing. Read `ServerAddressSettings.swift`, `PasswordSheets.swift`, `PeopleSettings.swift`.

Speed (web, phone, 150 ms per request): unchanged, settings pages show content after one round trip.

### Worst left

Web Library and imports (the naming editor's syntax line and template cards; the library check's
trash paragraph and "1,284 albums · 15,902 tracks"), web Account sources (arrow buttons per row),
iOS Library hub (blocked by #74).

## Round 3b: layout (2026-12-20)

Layout changes, not just wording. Web mean **6.9 → 7.4**; iOS Duplicates **6 → 7**.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web People | 7→8 | 8 | 6→7 | 7→8 | 7 | 8 | 7 | 7→8 | Invite is the first row of the list; bigger photos |
| Web Person | 7→8 | 7→8 | 7→8 | 7→8 | 7 | 8 | 7 | 7→8 | photo-first centred header; one back link on phones instead of two |
| Web Library and imports | 6→7 | 6→8 | 6→7 | 7 | 7 | 7→8 | 6 | 6→7 | what's in the library first (storage, check, tags), settings after; library check flat, "Tidy" with a glyph, no "1,284 albums · 15,902 tracks", one line about the trash; Ignore is an icon; naming presets as flat rows, no boxed banner |
| iOS Duplicates | 5→7 | 6→7 | 6→7 | 6→8 | 7 | 6→7 | 7 | 6→7 | "Keep best" in the toolbar, no "3 found, 865 MB"; ⋯ per album instead of "Remove 1"; no folder path on each copy (long-press copies it); bigger covers; copies that go are dimmed |
| iOS People | 7 | 7→8 | 7 | 7 | 7 | 7→8 | 7 | 7 | people first, then New members and approval under "Everyone" |
| iOS Person | 7 | 7→8 | 7→8 | 7 | 7 | 8 | 7 | 7→8 | photo-first centred header, as on the web |

Read `settings-page.tsx` (SettingsPage, PeopleSettings, PersonDetail, LibraryGroup), `library-health-panel.tsx`,
`naming-editor.tsx`, `LibraryHealthSettings.swift` (DuplicatesSettings), `PeopleSettings.swift`.
Left alone: PreferencesRows (open PR #91), SettingsView/SettingsKit (open PRs #91, #93).

Worst left: web Library and imports (the naming editor's template block is still long), web Account
sources (arrow buttons on every row), iOS Tags and covers.
