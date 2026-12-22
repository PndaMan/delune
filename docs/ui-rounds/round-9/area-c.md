# Round 9, interaction and feedback: Soulseek, Settings, People, Library, Explore, Stats (2026-12-22)

Pillar 5 rules and the shared pieces from round 9 A ([feedback.md](feedback.md)), applied across area C, plus
one new piece: settings that save as they change. Graded from code first, state by state, then web
Playwright shots (phone 390×844, mocked API; loading states shot with a 4 s API) and the iOS simulator shots
from CI.

Columns, 1–10: **Feedback** the pillar rules over every state; **Overall** the full rubric (Verbosity,
Hierarchy, Visual polish, Controls, States, Consistency, Speed). Feedback mean over these 23 screens
**5.7 → 8.2**; overall **7.9 → 8.2**.

## Settings save as they change

| | Web | iOS |
|---|---|---|
| A switch, picker or stepper | flips at once (`useAutosave` in `lib/autosave.ts`: optimistic, `meta.quiet`); success is the control itself | the same, by hand per screen (state first, then the call) |
| A text field | `CommitField` saves on leaving it or Enter, Escape puts the saved value back; `SavedTick` shows a tick inside the field for 1.4 s (150 ms fade) and the shared spinner while it runs | `CommitTextField` saves on Return or losing focus; `SavedTick` beside it |
| A failure | the old value comes back and `SaveError` says why with Try again, which sends the same change once more; no global toast as well | `SaveErrorRow(message:retry:)` under the section; `Haptics.error()` |

No "Saved" banners and no Save buttons on Notifications, Server, Library and imports, File naming, Automation,
People, Sharing and Downloads. The naming template saves when it reads (the preview has no error); a refused
one stays as typed with the reason. "Match my library" applies and saves at once, with Undo in the toast.

## Every screen

| Screen | Feedback | Overall | What changed |
|---|---|---|---|
| Web Notifications | 5→8.5 | 7.5→8 | ntfy and Discord fields waited on a Save button that also disabled Send a test; they save on leaving now with a tick in the field. Mute switches are optimistic and roll back with the reason and Try again. The push switch no longer turns into a spinner: it shows where it's going, with the spinner beside it. Three explanatory captions cut |
| Web Server | 5→8.5 | 7.5→8 | four fields and a Save button; each field saves on its own now (the form used to remount on every save, losing focus). A refusal says why under the list with Try again. Loading is four rows, not a grey block |
| Web Library and imports | 6→8 | 8→8 | lyrics and cover switches were not optimistic and failed with "Couldn't save."; now optimistic with the server's reason and Try again. Automation the same. File naming lost its sticky Save/Discard bar. Never played: Remove asked first; it goes at once with Undo (the existing trash Undo). Every grey block is skeleton rows |
| Web People and person | 5→8.5 | 8→8.5 | permission switches waited on the server (and disabled each other); optimistic now with Try again. "Remove from Navidrome?" became Mail's delete: back to People, "Removed Maya" with Undo, and Navidrome hears when the toast goes. Making or unmaking an admin still asks |
| Web Sharing and Downloads | 7→8 | 8→8 | already saved as they changed; failures gained Try again; Indexing and Rescan use the shared spinner; loading is rows |
| Web Connections, Other sources | 6→7 | 8→8 | spinners are the shared one; "Applying" lost its second spinner (the button has one). Save stays (see decisions) |
| Web Services, Diagnostics | 5→8 | 7.5→8 | a lone spinner (and "Checking everything") while loading; skeleton rows now |
| Web Bandcamp, Last.fm, ListenBrainz, Tags, Splits | 7→8 | 8→8 | button and refresh spinners are the shared `Spinner`; Bandcamp's loading blocks are rows |
| Web Messages | 6→8.5 | 8→8.5 | "Delete this conversation?" strip; now back to the list with "Conversation deleted" and Undo |
| Web Uploads | 6→8.5 | 8→8.5 | Block took a second tap; now it blocks with Undo (the server hears when the toast goes). The balance loads as lines, not a 256 px grey card |
| Web Soulseek user | 5→8 | 8→8 | a spinner under the name; now the presence and share lines as skeletons |
| Web Rooms, Soulseek people | 7→8 | 8→8 | refresh and Join spinners are the shared one |
| Web Explore shelf | 5→8 | 7.5→8 | a centred spinner on a blank page and a red line on failure; skeleton tiles in the grid, a skeleton title, `ErrorState` with Try again. The pick page loads as tiles |
| Web follow button | 6→8.5 | 8→8.5 | touch screens needed "Tap to unfollow" twice; now it unfollows at once with Undo, and following again while Undo is up is the Undo |
| Web Stats, Diary | 7→8 | 8→8 | the refresh spinner is the shared one |
| iOS Notifications | 5→8 | 7.5→8 | Save button gone: fields save on Return or leaving with a tick; mutes roll back on failure with Try again (they used to stay flipped); weekly digest failed silently, now it rolls back and says why. Loading shows rows, a load failure an `ErrorState` |
| iOS Server | 5→8 | 8→8 | fields and the trash stepper save as they change (latest answer wins); a spinner in a list row became skeleton rows |
| iOS Automation, Imports | 5→8 | 8→8 | failures reloaded silently (the error never showed once loaded); now the old value comes back with the reason and Try again |
| iOS Sharing, Downloads settings | 7→8 | 8→8 | failures gained Try again, which sends the refused change again |
| iOS person | 6→8.5 | 8→8.5 | "Remove from Navidrome?" became Undo (back to People first, then the row leaves). Every change buzzed `success`; silent now, failures keep `error`. The failure line has Try again |
| iOS Messages | 6→8.5 | 8→8.5 | swipe and menu Delete asked first; now Undo, full swipe allowed. From the conversation: back first, then the row leaves with Undo |
| iOS Uploads | 6→8.5 | 8→8.5 | "Block vinylghost?" sheet; now "Blocked vinylghost" with Undo, the server blocks when the toast goes. The `success` buzz is the removal's `impact` |
| iOS Soulseek user | 5→8 | 8→8 | spinners under the name and in the folder list; skeleton lines and rows |
| iOS Never played | 6→8.5 | 8→8.5 | "Move … to the trash?" removed; swipe (full swipe allowed) and menu remove at once, the Undo bar stays. The account devices QR breathes instead of a spinner |

## States

| Screen | Loading | Empty | Error | Offline | Partial | In progress | Success |
|---|---|---|---|---|---|---|---|
| Settings pages | skeleton rows in the list's shape | n/a | `LoadFailed` / `ErrorState`, Try again | same | a refused change rolls back alone | tick spinner in the field, the switch already moved | silent; a field's tick |
| People | avatar rows | "Connect Navidrome to add people" | `LoadFailed`, Try again | same | n/a | n/a | silent; Removed with Undo |
| Library panels | rows | "Everything gets played", "No split albums" | `ErrorState` / line with Try again | same | per-album lines | refresh icon turns | Undo toast for removals |
| Messages | rows | "No messages yet" | `ErrorState` | the composer says offline | n/a | n/a | Deleted with Undo |
| Uploads | balance lines | "You're not sharing anything yet" with one action | `ErrorState` | lists keep what they had | n/a | live rows with progress | Blocked with Undo |
| Soulseek user | name, then skeleton lines and folder rows | "Not on Soulseek" | the reason | same | folders stream in | n/a | n/a |
| Explore shelf | skeleton title and tiles | n/a | `ErrorState`, Try again; later pages a Try again button | same | more tiles load as skeletons | n/a | n/a |

## Decisions taken

- Fields save on leaving them or Enter (Apple Settings), not on every key: a half-typed URL would fail
  validation mid-word. Switches, pickers and steppers save at once.
- Success is the control itself; a field gets a small tick for 1.4 s (150 ms fade) because leaving a field
  shows nothing else. No "Saved" toasts.
- The own downloader and Connections keep an explicit Save (and Test): they're configurations checked together
  (a program with its arguments; addresses that restart delune), where a half-finished one shouldn't run.
- Undo covers removing a person, deleting a conversation, unfollowing, blocking a Soulseek user and Never
  played. Making or unmaking an admin, signing devices out, unlinking Bandcamp and fixing split albums or tags
  still ask: they change access or rewrite files, which Undo can't cover.
- A block is sent when its toast goes, like every Undo, so their uploads keep going for those six seconds.
- Following again while "Unfollowed" is still up runs the Undo instead of a new follow, so the waiting delete
  can't remove the new one.
- Per-person changes on iOS no longer play `success`: a switch already plays `selection`.
- #152 merged mid-round: its files are swapped too (shared `Spinner`/`InlineSpinner`, `LoadingState(inList:)` in
  `SettingsLoad` and `CheckLoad`, the disconnect buzz gone), and the health, tags and storage panels read their
  answers through `lib/library-reads.ts`: a missing list or field is empty (storage says "Nothing measured
  yet"), never a throw. The feedback baseline is down to one file (Identify, area B's).

## Worst left

1. iOS settings screens built on `SettingsLoad` that save elsewhere than the ones above still report a failure
   their own way; fold `SaveErrorRow` into `SettingsLoad`.
2. Web has no offline banner; settings fail into the inline line, which says why.

## Shots

Web, night, phone 390. Loading states shot with a 4 s API. iOS shots from CI are linked in the PR.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/notifications-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/notifications-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/server-saved-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/server-saved-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/server-failed-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/server-failed-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/person-remove-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/person-remove-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/conversation-delete-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/conversation-delete-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/uploads-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/uploads-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/user-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/user-loading-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/settings-loading-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-9-feedback-c/settings-loading-phone-after.jpg?raw=true) |
