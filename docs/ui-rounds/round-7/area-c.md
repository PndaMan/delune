# Round 7, colour and contrast: Soulseek, Settings, People, Library, Explore, Stats, Diary (2026-12-21)

Area C applies the round 7 tokens ([colour-tokens.md](colour-tokens.md), set by area A in #134): solid inks
at 4.5:1 or more, the accent only for the primary action, the current selection, unread dots and in-row
action words, orange `warning` apart from hi-res gold, and neutral progress. Graded from code first, then
web Playwright shots (phone 390×844 and desktop 1440, blue hour and night, mocked API, 150 ms) and the iOS
simulator shots from CI.

Columns as in [area-a.md](area-a.md): **Contr.**, **Accent**, **States**, **Overall** (full rubric).
Overall mean over these 20 screens **7.10 → 7.50**.

| Screen | Contr. | Accent | States | Overall | What changed |
|---|---|---|---|---|---|
| Web Settings, People | 6→9 | 7→8 | 8→8 | 7→7.5 | chevrons were `/70` (2.85:1 in blue hour), now tertiary ink; the Invite row's glyph sat on a purple wash, now on the neutral wash (the word keeps the tint: it is the row's action) |
| Web Library (storage, naming, health) | 8→9 | 5→8 | 7→8 | 6→7 | storage bars were purple, now ink for the library and secondary ink per person; the naming preview's file glyph and the library history's timeline dots were accent, now neutral |
| Web Sources | 4→9 | 8→8 | 8→8 | 7→7.5 | a switched-off source's order number was `/40` (about 1.9:1), now tertiary ink |
| Web Sharing | 8→9 | 5→8 | 6→8 | 7→7.5 | "In force now" was a purple pill, now a green word after the label (a state, not an action) |
| Web Notifications settings | 9→9 | 6→8 | 8→8 | 7→7 | the phone glyph sat in a purple circle, now neutral |
| Web Soulseek People | 8→9 | 4→8 | 7→8 | 7→7.5 | each person's initial was a purple or (favourites) gold disc, now one neutral monogram (Messages); the star says favourite |
| Web Uploads | 8→9 | 4→8 | 7→8 | 7→7.5 | the chart's sent bars, the sent arrow and the picked day were purple, now ink, with received bars in tertiary ink; a running upload's bar is ink; people are neutral monograms |
| Web Soulseek user | 8→9 | 5→8 | 6→8 | 8→8 | the initial was purple, now a neutral monogram; "Downloading" and its spinner were purple, now secondary ink, like every other busy state |
| Web Stats | 9→9 | 5→8 | 8→8 | 8→8 | the decade and source columns were purple at 75%, now tertiary ink with the tallest in ink |
| Web Explore | 8→9 | 6→8 | 6→8 | 7→7 | "from a person" under a shelf cover was purple, now secondary ink; a hunt ready to check is an orange gem, not the accent |
| Web Diary | 5→9 | 8→8 | 7→8 | 7→7.5 | suggested stars faded the whole row to 45% (about 2:1), now filled in tertiary ink beside real stars in the star colour |
| iOS settings rows | 9→9 | 8→8 | 8→8 | 7→7.5 | type scale applied now that #106 and #125 merged: values at row size 16 (were 14) in secondary ink, headers 13 semibold (were 15), the row glyph scales with Dynamic Type, the profile name on the title role |
| iOS Account, Notifications | 9→9 | 6→8 | 5→8 | 7→7.5 | "Allow in iOS Settings" was hi-res gold, now warning orange; this device's glyph was purple, now ink |
| iOS Soulseek People | 9→9 | 4→8 | 7→8 | 7→7.5 | initials were purple, favourites gold; now one neutral monogram; Uploading and Downloading glyphs were purple while busy, now ink |
| iOS Uploads | 9→9 | 4→8 | 7→8 | 7→7.5 | sent figure, chart bars, the picked day and "Show more" were purple, now ink and secondary ink |
| iOS Soulseek user | 9→9 | 5→8 | 6→8 | 8→8 | spinner and "Downloading" were purple, now `statusBusy`; monogram neutral |
| iOS Stats | 9→9 | 5→8 | 8→8 | 7→7.5 | share bars and columns were purple at 60–95% opacity, now ink for the first and tertiary for the rest; quality bars keep their tier colours |
| iOS Explore, pick, shelves, concerts | 9→9 | 5→8 | 6→8 | 7→7.5 | the pick's artist link, "from a person" and concert dates were purple, now secondary ink; "Getting" spins grey; "Asked" was green as if done, now secondary ink with its tick |
| iOS Diary, Diary album | 5→9 | 8→8 | 4→8 | 7→7.5 | stars were hi-res gold (gold is quality only) and suggestions 42% opacity (about 2:1); now the star token, suggestions solid tertiary |
| iOS Bandcamp, Naming, Invite done | 9→9 | 5→8 | 6→8 | 7→7.5 | Bandcamp "Downloading" purple → `statusBusy`; the naming preview's note glyph neutral; a new person's face is a neutral monogram, not a purple disc |

Messages and Rooms (web and iOS) need no change: unread dots and counts keep the accent (Mail), your own
bubbles are the accent (Messages), and the send button is the screen's one primary action. #136's work
stays as it was: Explore's big pick first, and the single Clear button on Notifications.

Patterns: one neutral monogram for people without pictures (Messages); charts in ink with the peak
emphasised, colour kept for quality tiers only (Apple Health and Screen Time draw single-series bars in
one neutral or system colour); grey progress until done (Helmarr's job rows); state words instead of
tinted pills.

## Decisions taken

- People without a picture get one neutral monogram everywhere in Soulseek, favourites included: the
  star beside the name says favourite, so the avatar doesn't also need to be gold.
- Single-series charts (Stats columns and share bars, the Uploads chart, Storage) are ink, with the top
  value in full ink and the rest tertiary; quality bars keep their tier colours.
- A suggested rating is filled stars in tertiary ink, not faded gold; real ratings use the `star` token.
  Gold means hi-res only.
- "Asked" on Explore's pick is secondary ink with its tick (waiting), not green (done).
- The Invite row's word keeps the accent (it is the row's action); only its glyph's wash goes neutral.
- "In force now" (sharing schedule) is a green word, not a purple pill.
- iOS settings rows: values at the row size (16) in regular weight, headers footnote 13 semibold, as
  round 6 C planned.

## Left for later

- Field and input borders are still under 3:1 (light `#c9cee2`, night 14% white). They are shared tokens
  (`--input`, iOS `fieldBorder`) that areas A and B also use, so they belong in one change for every area.
- `LibraryHealthSettings.swift` (held by #133) keeps its baseline count; `profile-menu.tsx` (another
  session's) still draws initials on a purple wash.
- The web Diary shot has no fixture data, so it was graded from code.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/uploads-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/uploads-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/uploads-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/uploads-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/soulseek-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/soulseek-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/soulseek-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/soulseek-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/stats-dark-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/stats-dark-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/stats-light-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/stats-light-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/user-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/user-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/user-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/user-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/library-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/library-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/library-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/library-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/sharing-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/sharing-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/sources-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/sources-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/people-light-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/people-light-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/notifications-dark-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/notifications-dark-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-diary-album-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-diary-album-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-soulseek-uploads-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-soulseek-uploads-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-stats-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-stats-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-soulseek-user-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-soulseek-user-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-explore-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-explore-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-settings-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-settings-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-invite-done-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-invite-done-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-people-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-7-colour-c/ios-people-after.jpg?raw=true) |

iOS before shots are from run 50730388531 (before #134); after from this PR's `ios-screenshots`. Every shot, light and dark: [pr-assets/ui/round-7-colour-c](https://github.com/PndaMan/delune/tree/pr-assets/ui/round-7-colour-c).
