# Round 11, general check A: consistency on the iPhone (2026-12-22)

Every iOS screen and state (the 108 demo screens in `ios/screens.json`) read from code on main at 005ac0fc, then
checked against the CI demo screenshots, before (a full run on this branch before any change) and after (the PR's
run). Each screen was compared with its web equivalent; where the iPhone differed without a platform reason, the
iPhone moved. The question for every pattern: does the same thing look and behave the same everywhere?

Rubric, 1–10: **V**erbosity, **H**ierarchy, visual **P**olish, **C**ontrols, **S**tates, consistency (**Cn**),
**Sp**eed. Overall is the rounded mean. Mean over the 42 screens below: **Consistency 7.38 → 8.44**, overall
**7.99 → 8.30** (8.24 and 8.22 before the fixes held for #164 went in).

## What was inconsistent, and what happened

| # | Where | Inconsistency | Done |
|---|---|---|---|
| 1 | Sheets | Six ways to close: an x at the top left (Inbox, Wishlist, hunt, download), an x at the top right (Pair a phone, the diary note's `SheetHeader`), "Done" at the top right with nothing to save (Hidden people), "Cancel"/"Done" text buttons that swapped sides (Invite, New password), and nothing at all (spectrogram, People here). Round 10 rule 2 says top left | One `SheetCloseButton` (`xmark`, `role: .close`) at the top left on every sheet, through `.sheetCloseButton()` / `.sheetBar(title)`. `SheetHeader` is gone |
| 2 | Sheets | Titles at three sizes: 28 in the content (Wishlist, as on the web), 17 in the bar (Notifications, Hidden people, Pair a phone, People here), 18 in the content (spectrogram, New password) | `SheetTitle`, 28 in the content (type scale `title`: "sheet titles"), on every sheet that has a title; the bar only names it for VoiceOver |
| 3 | Pushed pages | Two modifiers for the same thing, `.backTitle` (Search pages) and `.detailPage` (everything else), each hiding the bar title its own way | One `.detailPage(title)` in `UI/Components/DetailPage.swift`; `backTitle` deleted |
| 4 | Person page | The name in the bar and again as the hero, the "two titles" round 10 removed on the web | `.detailPage(username)`: the hero names it, the bar only for back, as Artist does |
| 5 | ⋯ menus | Five hand-rolled `Menu { } label: { Image("ellipsis") }` copies in bars (release, review detail, conversation, saved playlist) and three on rows with their own sizes (`.system(size: 15)`, `.rowTitle`, `frame(44)`) | `MoreMenu` in the bar, new `RowMoreMenu(subject:)` on a row (44 pt via `.hitTarget()`, "More for <row>") |
| 6 | Menus | Destructive items sometimes after a divider, sometimes straight after Search for it | A divider before the destructive group in every context and ⋯ menu (Apple's order: act, go, then destroy) |
| 7 | Row buttons | Unblock, Unhide, Fix, Review, Approve, Connect and Unlink each set their own font (`.bodyMedium`, `.body` semibold, `.detail` medium) and size | `.rowButton()` (small glass, `detail` semibold) and `.rowButton(prominent: true)` for the screen's one main action |
| 8 | People rows | Avatars at 36, 40, 44 and 48 in lists of people | `AvatarSize.row` = 44 everywhere (conversations, favourites, recents, room, hidden, blocked, uploaders, People, follows) |
| 9 | Empty sections | Six hand-rolled "nothing here" lines with different padding (`m`, `xl`, none) and one overlay (Hidden people) | `EmptyLine` for a section with nothing in it; `EmptyState` for a whole screen (Hidden people) |
| 10 | Swipes | Leading swipes are the row's positive action, but Import was green (`statusGood`) while Mark read, Approve and Review were the accent; a trailing non-destructive swipe (Spectrogram) was the accent; Fix sat on the trailing edge; Never played's Remove had no icon | Leading = positive, in the accent; trailing = destructive first (red), then `swipeNeutral`; Fix moved to the leading edge; Remove has its trash |
| 11 | Symbols | Message `bubble.left` and `bubble.left.fill`; Pause all `pause` beside Pause `pause.fill`; review tracks `play`/`pause`; Get `arrow.down` beside every other download's `arrow.down.to.line`; Remove `trash` on recents, Identify history and the diary, where nothing is deleted | One symbol per action. Media are filled. Remove takes `minus.circle` when it only leaves a list, `trash` when files go (Never played, a playlist) |
| 12 | Wording | "Retry" on the offline banner, "Try again" everywhere else; "Keep best" in the bar, "Keep the best" on the row and on the web; Bandcamp "Unlink" beside Last.fm and ListenBrainz "Disconnect" (and Disconnect is also the server); "Make playlist?" answered Yes/No | Try again; Keep the best; Unlink for accounts (the web's word for ListenBrainz and Bandcamp), Disconnect only for the server; Make playlist / Cancel (HIG Alerts: verbs, not Yes/No) |
| 13 | File naming | Still a Discard/Save bar in the toolbar with the back button hidden while dirty. Round 9 C took it off the web ("No Save bar: live save") but the iPhone kept it | Saves as it changes, as on the web: a choice at once, the template on Return or leaving the field and only when it reads, Match my library applies with Undo. `SavedTick` in the field, `SaveErrorRow` with Try again on a refusal. The template field is `.mono(.body)` (it was `.system(.body, design: .monospaced)`) |
| 14 | Inbox | Day headers hand-rolled at 18 pt | `SectionHeader`, like every other list |
| 15 | Type scale drift | 44 raw sizes left from round 6 in Search home, results, playlist import, upgrades/concerts and Library | All on `TypeRole` (the library count is `hero`); the baseline lines are gone |
| 16 | Spacing drift | 52 raw numbers left from round 8 in Settings (Admin, Library check, Library, SettingsKit) | All on `Spacing`; the baseline lines are gone |

### Held for #164, now in

Round 11's leftovers PR (#164) was editing nine of the files these fixes touch, so the same fixes for them waited
and went in after it merged: Downloads and its hunt and download sheets (close, Pause all, Get, the Review row
button, menus), Requests (Approve, menu), Ready to check and Review (Import tint, Spectrogram tint, play/pause, ⋯),
saved playlist (⋯), Messages, favourites, recents, blocked and uploads rows (avatars, Unblock, menus), and
Identify's close (`SheetCloseButton`, `role: .close`). `web/test/ios-consistency.test.ts` has no pending files
left, so CI holds every screen to the rules.

### Checked and the same

Large vs inline titles: every tab root and pushed page shows its title in the content (`PageTitle` 34 or a hero)
and keeps the bar clear; conversations and rooms keep Messages' inline title with the person in the bar (platform
reason). Toolbars: the tab roots' bar is the moon, ⋯, bell and avatar; Add is `plus` on Downloads and People.
Loading is skeletons through `LoadingState` everywhere except the four page spinners round 9 listed (Identify is
the leftovers PR's). Haptics: the five calls only, no doubles (`Toasts.shared.error` plays the error, nobody plays
it again). Dynamic Type: every text and glyph is on a role; the fixed sizes left are marked `// type-scale: fixed`
(initials in avatars, badges on covers). One `.glassProminent` per screen; the hunt sheet's two are exclusive
branches.

### Not changed

The tab set, the avatar-to-Profile sheet (it has no x: it closes by a swipe down, which rule 2 allows), Review as
Ready to check on the iPhone, Soulseek search in the Search circle. Uploads keep "Cancel" (the web says "Cancel
upload"; the file stays yours).

## Pattern library

| Need | Use | File |
|---|---|---|
| A tab's root | `.deluneTopBar(title)` + `PageTitle(title)` as the first row | `UI/Components/TopBar.swift`, `UI/Components/PageTitle.swift` |
| A pushed page | `.detailPage(title)` + `PageTitle` or a hero | `UI/Components/DetailPage.swift` |
| A settings page | `SettingsPage(title) { … }`, `SettingsLabel`, `SettingsToggle`, `SettingsValue`, `SettingsHeader`, `SettingsLoad` | `Screens/Settings/SettingsKit.swift` |
| A section | `SectionHeader(title)` (22), `SettingsHeader` (13) inside settings | `UI/Components/PageTitle.swift`, `SettingsKit.swift` |
| A sheet | `.glassSheet(…)`; inside, a `NavigationStack` with `.sheetBar(title)` and `SheetTitle(title)`, or `.sheetCloseButton()` when the content is its own header (hunt, download) | `UI/Components/GlassSheet.swift` |
| A row | `FlatRow(title, detail:, note:) { art } trailing: { … }` + `.flatListRow()`; `.titleRow()` for rows without a separator | `UI/Components/FlatRow.swift`, `Screens/Downloads/LibraryKit.swift` |
| Art in a row | `CoverArt(…, size: CoverSize.row)` (56), `CoverSize.small` (48); people `AvatarSize.row` (44) | `UI/Theme/Metrics.swift`, `UI/Components/FlatRow.swift` |
| A button on a row | `.rowButton()`, `.rowButton(prominent: true)` | `UI/Components/FlatRow.swift` |
| More actions | `MoreMenu { }` in the bar, `RowMoreMenu(subject:) { }` on a row; act, go, divider, destroy | `UI/Components/TopBar.swift` |
| The one main action | `StickyActionButton` / `.stickyAction(…)` (`.glassProminent`) | `UI/Components/StickyActionButton.swift` |
| Status in a row | `StatusLine(text:, systemImage:, color:)` with the state colours | `Screens/Downloads/LibraryKit.swift` |
| Nothing, waiting, failed | `EmptyState`, `LoadingState(.rows/.tiles/.header, inList:)`, `ErrorState(error) { retry }`; `EmptyLine` for one empty section | `UI/Components/StateViews.swift`, `UI/Components/Skeleton.swift` |
| A setting changed | state first, then the call; `CommitTextField`, `SavedTick`, `SaveErrorRow` | `UI/Components/SaveState.swift` |
| Took effect, can undo | `Toasts.shared.undoable(…)`, `Removals.shared.runWithUndo(…)`; errors `Toasts.shared.error` | `UI/Components/Toast.swift`, `App/Removals.swift` |
| A physical moment | `Haptics.success/warning/error/selection/impact` | `UI/Haptics.swift` |

Swipes: leading is the row's positive action (Import, Mark read, Approve, Review, Fix) in `.brand`; trailing is
the destructive action first (Delete `trash`, Remove `minus.circle`, Stop/Cancel `xmark`), then neutral ones
(Pause, Spectrogram, Try someone else) in `.swipeNeutral`. Full swipe only where Undo or the action itself makes it
safe. A row's context menu has the same actions as its swipes, plus where it leads.

Symbols: add `plus`, more `ellipsis`, close `xmark`, delete `trash`, remove from a list `minus.circle`, stop
`xmark`, download/get `arrow.down.to.line`, search `magnifyingglass`, wishlist `bookmark`, play/pause/resume
`play.fill`/`pause.fill`, try again `arrow.clockwise`, message `bubble.left`, shares `folder`, share
`square.and.arrow.up`, copy `doc.on.doc`.

`web/test/ios-consistency.test.ts` (in `bun test`) checks: one close (no other `Button("Close", systemImage:
"xmark")`, no `SheetHeader`), one `DetailPageModifier`, no `.backTitle`, one symbol per action title, filled media
symbols, no hand-rolled ⋯, no "Retry", no green leading swipe, and File naming without Save or Discard.

## Every screen

Before → after. Screens with several demo states are one row; the states are in brackets.

| Screen | V | H | P | C | S | Cn | Sp | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Search home (search, search-home, typeahead, cleared, identified) | 8→8 | 8→8 | 8→8.5 | 8→8 | 8→8 | 7→8.5 | 8→8 | 8→8 | The album count on the type scale's `hero`; recents' Remove is `minus.circle` |
| Search results (results, running, owned, nothing, fixed, failed) | 8→8 | 8→8 | 8→8 | 8→8 | 8→8.5 | 7→8.5 | 8→8 | 8→8 | No-filters-match is `EmptyLine`; 11 raw sizes on roles |
| Release (release-sheet, release-repeat) | 8→8 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8→8 | 7.5→8.5 | 8→8 | 8→8.5 | `MoreMenu`; `.detailPage` |
| Album | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8→8.5 | 8→8 | 8.5→8.5 | No tracklist is `EmptyLine` |
| Artist (artist, artist-failed, artist-concerts) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8→8.5 | 8→8 | 8.5→8.5 | `.detailPage` |
| Song | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8→8.5 | 8→8.5 | 8→8 | 8→8.5 | No words is `EmptyLine` |
| New releases (radar, radar-empty) | 8.5→8.5 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8.5 | 8→8 | 8→8 | `.detailPage` |
| Your library (stats, stats-forbidden) | 8→8 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | Checked |
| Playlist import | 8→8 | 8→8 | 8→8 | 7→8 | 8→8 | 6.5→8 | 8→8 | 7.5→8 | Make playlist / Cancel, not Yes/No; 7 raw sizes on roles |
| Hidden people | 8→8.5 | 7→8 | 7→8 | 6.5→8.5 | 6→8.5 | 5.5→8.5 | 8→8 | 7→8.5 | x at the top left, not Done; 28 title; `EmptyState` instead of an overlay line; `.rowButton()`; 44 avatars |
| Link Bandcamp, SoundCloud | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | Checked |
| Downloads (downloads, empty, offline) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8.5→8.5 | 7.5→8.5 | 8→8 | 8→8.5 | Offline banner says Try again; Review is `.rowButton()`, Pause all `pause.fill`, a divider before Stop |
| Download and hunt sheets (download-sheet, hunt-free) | 8→8 | 8→8 | 8→8 | 8→8.5 | 8→8 | 7.5→8.5 | 8→8 | 8→8.5 | The shared close x; Get is `arrow.down.to.line` |
| Requests | 8→8 | 8→8 | 8→8 | 8→8.5 | 8→8 | 7.5→8.5 | 8→8 | 8→8.5 | Approve is `.rowButton()`; a divider before Remove |
| Add music (add-music, add-music-failed) | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | Checked |
| Wishlist (wishlist, wishlist-failed) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8→8 | 8.5→8.5 | `SheetTitle` and `.sheetBar` |
| Ready to check, Review (review, review-empty, ready-to-check, imported-album) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 7.5→8.5 | 8→8 | 8.5→8.5 | Import swipes in the accent; dividers before Delete and Remove |
| Review detail (review-detail, review-deleted, review-playing) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8.5→8.5 | 7.5→8.5 | 8→8 | 8→8.5 | `MoreMenu`; filled play and pause; Spectrogram swipe neutral |
| Spectrogram (review-spectrogram) | 8.5→8.5 | 7.5→8 | 8→8.5 | 6→8 | 8→8 | 6→8.5 | 8→8 | 7.5→8 | Had no close and an 18 pt title; now the x and `SheetTitle` |
| History (history, history-empty) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8.5→8.5 | 8→8 | 8→8 | 8.5→8.5 | Checked |
| Notifications (inbox, inbox-empty) | 8.5→8.5 | 7.5→8.5 | 8→8.5 | 8.5→8.5 | 8.5→8.5 | 7→8.5 | 8→8 | 8→8.5 | 28 title in the content like Wishlist; day headers are `SectionHeader` |
| Soulseek people (soulseek, soulseek-offline) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8.5→8.5 | 7.5→8.5 | 8→8 | 8→8.5 | Avatars `AvatarSize.row`; Unblock is `.rowButton()`; No rooms is `EmptyLine` |
| Messages, conversation | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8→8 | 7.5→8.5 | 8→8 | 8→8.5 | Conversation ⋯ is `MoreMenu` with a divider before Delete; Messages rows take `AvatarSize.row` and a divider before Delete |
| Rooms, room (soulseek-rooms, soulseek-room) | 8.5→8.5 | 8→8 | 8→8.5 | 7.5→8.5 | 8→8.5 | 7→8.5 | 8→8 | 8→8.5 | No rooms is `EmptyLine`; People here is a sheet with the x, its title the menu's label, 44 avatars |
| Uploads | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8→8 | 7.5→8.5 | 8→8 | 8→8.5 | Avatars `AvatarSize.row`; a divider before Cancel |
| Person (soulseek-user) | 8.5→8.5 | 7.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 7→8.5 | 8→8 | 8→8.5 | Named once; no folders match is `EmptyLine`; Message is `bubble.left` |
| Explore (all nine states), shelf, pick | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8.5→8.5 | Checked |
| Upgrades, concert city | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 7→8.5 | 8→8 | 8→8 | 13 raw sizes on roles |
| Profile (profile, profile-explore, settings) | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8.5→8.5 | Checked |
| Account, devices, notifications (account-sources, devices) | 8→8 | 8→8 | 8→8 | 7.5→8.5 | 8→8.5 | 7→8.5 | 8→8 | 8→8 | Pair a phone closes at the top left with a 28 title; Nothing to send to yet is `EmptyLine`; Last.fm and ListenBrainz say Unlink |
| Appearance | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8.5→8.5 | Checked |
| Server (server-settings, locked, readonly), services | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 7.5→8.5 | 8→8 | 8→8 | Health's Fix is `.rowButton()`; spacing on the scale |
| People (people, person, readonly, defaults) | 8.5→8.5 | 8→8 | 8→8 | 8→8 | 8→8 | 8→8.5 | 8→8 | 8→8 | 44 avatars |
| Invite, New password (invite, invite-done, reset-password) | 8→8.5 | 7.5→8 | 7.5→8 | 6.5→8.5 | 8→8 | 5.5→8.5 | 8→8 | 7.5→8 | Cancel/Done text buttons that swapped sides are the x at the top left; New password's 18 pt header is `SheetTitle` |
| Library (hub, duplicates, mixed quality, tags, storage, splits, split, unplayed, library-check) | 8→8 | 8→8 | 7.5→8 | 7.5→8.5 | 8→8 | 6.5→8.5 | 8→8 | 7.5→8 | `RowMoreMenu`; Fix on the leading edge; Keep the best in both places; Remove has its trash; 52 raw spacings and 7 raw sizes on the scales |
| File naming | 8→8.5 | 8→8 | 8→8 | 6→8.5 | 7.5→8.5 | 5→8.5 | 7.5→8.5 | 7→8.5 | Saves as it changes like the web; no Save or Discard, no hidden back; tick in the field; Try again under it; Undo on Match my library |
| Transfers, sharing, follows | 8→8 | 8→8 | 8→8 | 8→8 | 8→8 | 7.5→8.5 | 8→8 | 8→8 | Unblock is `.rowButton()`; 44 avatars |
| Bandcamp | 8→8 | 8→8 | 8→8 | 7.5→8 | 8→8 | 7→8.5 | 8→8 | 8→8 | Unlink is `.rowButton()` |
| Diary, diary album | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8→8 | 7.5→8.5 | 8→8 | 8→8.5 | Remove is `minus.circle` (the album stays); the note sheet closes at the top left with a 28 title |
| Playlists, playlist, missing | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8.5 | 8.5→8.5 | 7.5→8.5 | 8→8 | 8→8.5 | The saved playlist's ⋯ is `MoreMenu` |
| Sign in, pairing | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8.5→8.5 | 8→8 | 8.5→8.5 | Checked (Cancel at `.cancellationAction`, the top left) |
| Identify (five states) | 8→8 | 8.5→8.5 | 8.5→8.5 | 8→8 | 8→8 | 7.5→8.5 | 8→8 | 8→8 | The shared close x (`role: .close`); Remove on its shelf is `minus.circle` |

## Web, read from code

The web equivalents agree on: sheet titles at 28 in the content, close at the top left (round 10 B), Try again,
Keep the best, Unlink for ListenBrainz and Bandcamp, File naming without a Save bar, `SectionHeader` for groups,
one empty-state component. Two web differences are for the web agent: Last.fm still says Disconnect on the web
(`lastfm-link.tsx`), and the web's ListenBrainz and Bandcamp say Unlink, which the iPhone now matches.

## Screenshots

Before and after on [`pr-assets/ui/round-11-ios`](https://github.com/PndaMan/delune/tree/pr-assets/ui/round-11-ios).
