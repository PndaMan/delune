# Round 3: Soulseek (2026-12-19)

Mean **6.35 → 7.06** over 17 screens. Graded from code first (every state and branch), then
web shots (phone 390×844, desktop 1440, mocked API, 150 ms). iOS grades are provisional until
the CI shots confirm them. Before grades are re-graded from code, so some sit below round 1's.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| Web Soulseek | 7→8 | 6→8 | 6→7 | 6→7 | 5→7 | 7 | 6 | 6→7 | lookup first, stats last; flat favourite and recent rows; tabs fit a phone; Sent/Received as on iOS |
| Web Soulseek, offline | 7→8 | 6→8 | 6→7 | 6→7 | 3→7 | 5→7 | 6 | 6→7 | said nothing when Soulseek was down; now a moon and "Reconnecting in 30 s" |
| Web Messages | 6→8 | 7 | 6→7 | 7 | 6→7 | 7 | 6→7 | 6→7 | no "Pick a conversation…" sentence; no box on phones |
| Web Conversation | 6→8 | 6→8 | 5→7 | 6→7 | 5→7 | 5→8 | 3→7 | 5→7 | bubbles like iOS; name opens shares; "Say hello to vinylghost."; error state; refetch loop gone |
| Web Rooms | 5→8 | 7 | 6→7 | 6→7 | 6→7 | 7→8 | 5→7 | 6→7 | "Open “x”" row instead of "Press Enter…"; "No rooms yet"; no 1.5 s wait on refresh |
| Web Room | 4→8 | 6→7 | 5→7 | 6→8 | 5→7 | 5→8 | 3→7 | 5→7 | "Not in hip-hop yet" and one Join; bubbles with names; refetch loop gone |
| Web Uploads | 7 | 7 | 5→7 | 7 | 7 | 6→7 | 6 | 6→7 | flat lists, no boxes; no per-person progress bars |
| Web Soulseek user | 6→7 | 7 | 6→7 | 5→7 | 7 | 5→8 | 6 | 6→7 | facts as two lines like iOS; Message button (iOS had one); "Saved 3 h ago" |
| Web Settings, sharing | 7 | 7 | 6→7 | 6→7 | 7 | 6→7 | 7 | 7 | slots, files per person, relays as label + number rows |
| iOS Soulseek | 6 | 6 | 7 | 7 | 7 | 7 | 7 | 7 | blocked: PeopleRows.swift is in #74 |
| iOS Soulseek, offline | 6 | 6 | 7 | 7 | 7 | 7 | 7 | 7 | blocked: PeopleRows.swift is in #74 |
| iOS Messages | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Conversation | 7 | 8 | 8 | 7 | 7 | 7 | 7 | 7 | - |
| iOS Rooms | 6→7 | 7 | 7 | 7 | 7 | 7 | 6→7 | 7 | "No rooms yet"; no 1.5 s wait on refresh |
| iOS Room | 6→7 | 7 | 8 | 7 | 7 | 7→8 | 7 | 7 | "No messages yet", same as web |
| iOS Soulseek uploads | 5 | 8 | 7 | 7 | 7 | 6 | 7 | 7 | blocked: UploadsRows.swift is in #74 |
| iOS Soulseek user | 5→6 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | spinners instead of "Asking the Soulseek server" and "Fetching everything…"; "Saved 3 h ago" |

### Speed

Web, phone, 150 ms per request. An open conversation or room refetched itself and the overview
every ~150 ms: the overview's query key `["chat"]` was a prefix of every thread's, so
invalidating it refetched the thread, which invalidated it again.

| Page | Requests in 30 s, before | After | First content, before → after (ms) |
|---|---|---|---|
| Conversation | 431 | 9 | 359 → 337 |
| Room | 435 | 9 | 313 → 331 |
| Soulseek | 9 | 9 | 527 → 486 |

Sending a message now shows the server's reply at once instead of waiting for a refetch.
Room refresh, web and iOS, no longer sleeps 1.5 s: the new list arrives on the chat stream.

### Changelog

- Web Soulseek: your Soulseek name with the moon on top (or what's wrong when it's down), then
  the lookup, Favourites and Recently browsed as flat rows, then Sharing, Uploading, Downloading,
  Sent, Received. "Relaying searches to" gone. No access is "No access", as on iOS. Tabs share
  the width on phones instead of cutting off Uploads. Bytes reach TB ("1.9 TB", was "1930.0 GB").
  Read `soulseek-page.tsx`, `soulseek-indicator.tsx`, `favourite-star.tsx`, `format.ts`.
- Web Messages and Rooms: no helper sentences; an empty pane shows a faint icon; no box on
  phones. Read `messages-page.tsx`, `rooms-page.tsx`, `chat.ts`.
- Web Conversation and Room: bubbles, ours on the right, like iOS; names only over other people's
  lines in rooms; a time between quiet stretches. Conversation name opens their shares (the
  Shares button is gone). Loading no longer flashes "Say hello"; errors show Try again. A room you
  aren't in shows "Not in hip-hop yet" and one Join. Read `chat-thread.tsx`.
- Web Uploads: flat lists; per-person bars and "last 1 h ago" gone; albums show people and size.
  Read `uploads-page.tsx`.
- Web Soulseek user: "48,211 files in 3,120 folders" and "8.9 MB/s, free slot now" instead of a
  label/value grid; Message button. Read `user-page.tsx`.
- Web Sharing: the three number fields are label + number rows. Read `sharing-settings.tsx`.
- iOS Rooms, Room, Soulseek user: shorter empty and loading states; no fixed wait on refresh.
  Read `ChatRows.swift`, `ConversationView.swift`, `ChatThread.swift`, `SoulseekScreen.swift`,
  `SoulseekUserView.swift`, `SoulseekBits.swift`, `SoulseekModel.swift`, and (blocked)
  `PeopleRows.swift`, `UploadsRows.swift`.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-soulseek-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-soulseek-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-soulseek-offline-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-soulseek-offline-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-messages-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-messages-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-conversation-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-conversation-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-rooms-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-rooms-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-room-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-room-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-room-not-joined-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-room-not-joined-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-uploads-desktop-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-uploads-desktop-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-user-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-user-phone-after.jpg?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-settings-sharing-phone-before.jpg?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-3-soulseek/web-settings-sharing-phone-after.jpg?raw=true) |

### Worst left

iOS Soulseek and its offline state (stats before the lookup; blocked by #74), iOS Soulseek
uploads (blocked by #74), Web Uploads (empty "Sending now" section still shows).
