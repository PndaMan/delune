# Round 3: Explore and Profile (2026-12-19)

Mean **6.71 → 6.94** over 31 screens (iOS and web). Graded from code first, then screenshots: web
with Playwright (phone 390×844, desktop 1440, mocked API, 150 ms), iOS from CI demo shots (PR #85's
run confirms every iOS screen that changed).

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| iOS Explore | 6 | 8 | 7 | 6 | 7 | 7 | 8 | 7 | blocked (#74 ExploreView): Get best copy pill under every Out now card; reason line under the hero |
| iOS Explore album | 6→7 | 8 | 7 | 7 | 7 | 7 | 7 | 7 | "Like OK Computer, Kid A" instead of "Similar to:" |
| iOS Explore album, not for me | 7 | 8 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Explore, needs plays | 6 | 8 | 7 | 7 | 7 | 7 | 8 | 7 | blocked (#74) |
| iOS Explore, needs sign-in | 5 | 7 | 6 | 7 | 7 | 7 | 8 | 7 | blocked (#74): "Explore can't see your plays" line |
| iOS Explore, library only | 6 | 8 | 7 | 7 | 7 | 7 | 8 | 7 | blocked (#74) |
| iOS Explore, empty | 8 | 7 | 6 | 6 | 7 | 7 | 8 | 7 | blocked (#74): no way forward from the empty moon |
| iOS Explore, outdated server | 7 | 6 | 6 | 5 | 6 | 7 | 8 | 6 | blocked (#74): dead end, no action |
| iOS Profile | 7→8 | 8 | 7→8 | 6 | 7 | 7 | 7 | 7 | "Most played" instead of "Explore listens to"; no tick on covers that are all in the library. Toggle row blocked (#74 SettingsView) |
| iOS Profile, Explore shelf | 7→8 | 8 | 7→8 | 6 | 7 | 7 | 7 | 7 | same shelf |
| iOS Library stats | 7 | 7 | 7 | 7 | 7 | 8 | 6 | 7 | - |
| iOS Library stats, no access | 8 | 6 | 6 | 8 | 7 | 7 | 8 | 7 | - |
| iOS New releases | 5 | 7 | 6 | 6 | 7 | 6 | 7 | 6 | blocked (#67, #74 RadarCard in SearchHome.swift): three text lines, Soon badge, "Get it when it's out" |
| iOS New releases, empty | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Diary | 7→8 | 8 | 8 | 7 | 7 | 7→8 | 7 | 7→8 | "Can't reach your ratings", same words as web |
| iOS Diary album | 7 | 8 | 7→8 | 6→7 | 7 | 7 | 7 | 7 | Note under ⋯ (tap the note to edit); Log only shows when the album isn't logged |
| iOS Diary conflicts | 5→7 | 6→7 | 6 | 7 | 7 | 6→8 | 7 | 6→7 | buttons say Navidrome and File over the stars, not "Keep Navidrome's" / "Keep the file's" |
| iOS Concert city | 7 | 6 | 5→6 | 6→7 | 7 | 6→7 | 7 | 6→7 | Turn off is a flat red row, not a big glass button |
| iOS Artist concerts | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Upgrades | 6 | 7 | 6→7 | 6→7 | 7 | 7 | 7 | 7 | Upgrade on each row is plain glass; Upgrade all is the one filled button |
| iOS Components | 7 | 5 | 6 | 6 | 6 | 6 | 7 | 6 | dev gallery, not graded for change |
| iOS Cover states | 8 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| Web Explore rows on Search (Out now, New releases) | 6→7 | 7 | 6→7 | 5→7 | 7 | 6 | 6 | 6→7 | no Get best copy under every Out now cover; strip titled "New releases" like its page |
| Web New releases | 5→7 | 7 | 6→7 | 6→7 | 7 | 6 | 6 | 6→7 | title, artist, date; a bookmark icon instead of "Get it when it's out"; cover tick or ring instead of "In your library" / "Downloading"; no Soon badge |
| Web New releases, empty | 8 | 7 | 7 | 7 | 7 | 7 | 6 | 7 | - |
| Web Library stats | 8 | 8 | 7 | 7 | 7 | 8 | 6 | 7 | - |
| Web Library stats, no access | 8 | 6 | 6 | 7 | 7 | 7 | 6 | 7 | - |
| Web Diary | 7→8 | 7 | 7 | 7 | 7 | 6→7 | 6 | 7 | "Conflicts" and "Can't reach your ratings", as on iOS |
| Web Diary album | 7 | 8 | 7 | 7 | 7 | 7 | 6 | 7 | - |
| Web Diary conflicts | 5→7 | 6→7 | 5→7 | 7 | 7 | 6→8 | 6 | 6→7 | Navidrome and File buttons side by side, under the song on phones; "All settled" when empty |
| Web Upgrades (Settings, library) | 6 | 7 | 6 | 6→7 | 7 | 6→7 | 6 | 6→7 | Upgrade per row is outline; "Nothing to upgrade" as on iOS. Graded from code (the settings page needs fixtures this round didn't have) |

### Blocked

Files touched by open PRs, left alone: `ExploreView.swift`, `ExploreShelves.swift` (#74),
`ExploreModel.swift` (#76), `SettingsView.swift` (Profile, #74), `SearchHome.swift` (RadarCard, #67
and #74), `ArtistView.swift` (#74, and the Search/Artist area). #74 merged while this round ran;
iOS Explore (all its states), the Profile list and the iOS New releases cards are next round's.

### Changelog

- iOS Explore album: "Like OK Computer, Kid A" instead of "Similar to:". Read `PickView.swift`.
- iOS Profile: the shelf is "Most played"; no tick on every cover (they're all in the library).
  Read `SeedShelf.swift`, `SettingsView.swift`.
- iOS Concerts: Turn off is a flat red row. iOS Upgrades: one filled button (Upgrade all), rows
  plain glass. Read `WatchViews.swift`.
- Diary, iOS and web: "Can't reach your ratings", "Conflicts". Conflict buttons say Navidrome and
  File over their stars (VoiceOver still says "Keep Navidrome's"); "All settled" on both. iOS
  Diary album: Note under ⋯, the note itself opens the editor, Log only when unlogged. Read
  `DiaryView.swift`, `DiaryAlbumView.swift`, `DiaryConflictsView.swift`, `diary-page.tsx`, `diary.ts`.
- Web New releases: title, artist, date and a bookmark icon; the cover's tick or ring replaces "In
  your library" and "Downloading"; no Soon badge or kind. The Search strip uses the same card and
  is titled "New releases". Read `radar-page.tsx`.
- Web Out now: covers only (landed first in #84, same change). Upgrades: outline Upgrade per row,
  "Nothing to upgrade". Read `watch-rows.tsx`.
- Read, no change: `StatsView.swift`, `RadarView.swift`, `ComponentGallery.swift`,
  `stats-page.tsx`, `diary-route.tsx`.

### Speed

Web, phone, 150 ms per request, first content in ms: unchanged by this round (no load-path
changes). New releases 510, Library stats 511, Diary 530, Conflicts 650 (diary, then conflicts:
the conflicts query waits on `/diary` to learn whether file sync is on).

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-radar-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-radar-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-home-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-home-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-diary-conflicts-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-diary-conflicts-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-diary-cant-rate-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/web-diary-cant-rate-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-profile-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-profile-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-explore-album-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-explore-album-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-diary-conflicts-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-diary-conflicts-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-concert-city-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-concert-city-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-upgrades-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui-round-3-explore-profile/ios-upgrades-after.jpg?raw=true) |

### Worst left

iOS New releases, iOS Explore needs sign-in, iOS Explore outdated server: all 6, all blocked by open PRs.
