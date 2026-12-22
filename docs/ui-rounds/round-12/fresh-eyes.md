# Round 12, general check B: fresh eyes (2026-12-22)

The last UI round. A brand-new person does eleven first-run tasks end to end, on the web (phone 390 and
desktop 1440, mocked API at 150 ms) and on the iPhone (from the code and the CI demo screens), having read
only the README and the book's quick start. Earlier rounds' docs were read after the walkthrough.

**Rubric** for tasks: 1–10, "a new person gets it done without help". Screens use the full rubric
(Verbosity, Hierarchy, Visual polish, Controls, States, Consistency, Speed; 7 = polished indie, 9 = Apple).

## Walkthrough

### 1. Install and sign in, or first-run setup

README → quick start → `install.sh` → `delune setup`, or open the web app first. Sign-in is one moon, two
fields and Sign in: nothing to learn. The web's first run was the problem: **three forms open at once**
(music folder, Navidrome, Soulseek), each with Test and Save and apply, so the page is a wall of nine fields
and three primary buttons. Each row's status was a sentence cut off mid-word ("Not set — approved albums
have nowhere t…"). The quick start said to press **Download**; there is no Download button on an album, it's
**Get best copy**. iPhone: Sign in or "Other server" is clear.

### 2. Pair a phone

Avatar → **Pair a phone** → a QR code and the server's address. The iPhone's pairing screen says where the
code is ("Pair a phone on the web"). No hesitation; the README says the same.

### 3. Search for an artist and get a full album in the best quality

"Radiohead" gives the artist, their albums and Soulseek copies. **Get best copy** shows only when the search
names an album, or on the album page: fine, one tap more than Apple Music's Get, same as Plexamp. Hesitations:
copies of an album already downloading from someone else said **"Another copy"** (meaning: you're already
getting it). iPhone: the same flow with the quality menu beside Get best copy; no hesitation.

### 4. Watch it download, then review and import it

The button turns into its status and opens Downloads. Downloads leads with Ready to check, then Requests and
Best copies, then On the way (round 5's order: what needs you first). Review shows the tracklist, quality and
the one problem, with **Import** pinned. Hesitations: on the web a failed download's retry is a **▷ play
triangle**, which reads as "play the album"; the iPhone uses ↻.

### 5. Find it in the library and play it

**Dead end on both.** delune has no library browser (Navidrome is the library), and an album you own opened
on a page whose only action was Find on Soulseek. Nothing on either platform said how to play it; the only
"Play in Navidrome" was hidden in a long-press on an Explore shelf. Apple Music, Plexamp and Nautiline put
Play first on an album you own.

### 6. Add something to the wishlist

Album ⋯ → Add to wishlist (iPhone), or the bookmark beside Search opens the wishlist with a field to add to
it (web and iPhone). Clear once found; the bookmark is the only way in on the web's Search.

### 7. Import a playlist

Paste the link into Search: the albums its songs are on, owned ones greyed, **Get 3 albums**. Hesitations on
the web: Get used a gem icon (Get is ↓ everywhere else), and the year ran into the artist ("Mitski 2018").

### 8. Use Soulseek: search, browse a user, message

Search searches Soulseek; the Soulseek tab has a username field with Browse, favourites, and each person's
page has **Message**. Clear on both.

### 9. Request an album as a non-admin

**Dead end on the web**, a long way round on the iPhone. Someone who may ask but not download (a Listener, or
a Member without Download) saw no Get best copy and nothing in its place: the web album page showed a lone
search icon, the iPhone a Find on Soulseek button that leads to a list of copies, then a copy, then "Request
this album" at its foot. Explore already had **Ask for it** for them; nothing else did. Overseerr and Plex
put Request where Get would be.

### 10. Change a setting, and invite a person

Avatar → Settings: flat rows under You, Soulseek, Library and Server; changes save as you go. People →
Invite asks for a name and a username and hands over a password to pass on. Clear on both.

### 11. Recover from errors

- **Server down**: the whole web app became "Can't reach delune." and stayed so until you pressed Try again,
  even once the server was back. Apple Music and Plexamp reconnect by themselves.
- **Soulseek offline**: a search said "Soulseek isn't connected." with Try again, and nothing about where to
  fix it, even for an admin. Apple's pattern is the button that goes to the fix.
- **A failed download**: the reason in red on the row ("vinylghost went offline"), and the ▷ retry above.
- Titles ended in a full stop only in error states ("Can't reach delune."), nowhere else.

## Issues, ranked by how much they'd confuse a new person

| # | Issue | Platforms | Fix | Pattern from |
|---|---|---|---|---|
| 1 | No way to play an album you own (task 5) | both | **Play in Navidrome** is the album page's primary action when the library has it; the server sends the album's Navidrome link (`navidrome_link` on the library match). Find on Soulseek moves under ⋯ | Apple Music, Plexamp: Play first on an owned album |
| 2 | People who can only ask had no button (task 9) | both | **Ask for it** where Get best copy would be (search results, album page), filing a request for the album as Explore does; it turns into **Asked**, which opens Downloads | Overseerr / Plex: Request in Get's place |
| 3 | First run opens three forms at once, statuses cut off (task 1) | web | Only the first connection still missing starts open, so setup is one step at a time (saving restarts and opens the next); statuses are two words ("Not set", "Not connected", "Not signed in") | Plex Media Server's first-run setup: one step at a time |
| 4 | Server down never recovers by itself (task 11) | web | Can't reach delune tries again every 5 s and the moment the browser is back online, for the whole app and every page | Apple Music, Plexamp |
| 5 | Soulseek offline gives no way to the fix (task 11) | web | Admins get **Open Connections** beside Try again | Apple's ContentUnavailableView with the action that fixes it |
| 6 | "Another copy" on results (task 3) | web | The same words as your own copy: Downloading, In review, Imported; nothing when someone else's copy failed | Apple Music's single download state per album |
| 7 | Failed download's retry is ▷ (task 4, 11) | web | ↻ Retry, as on the iPhone | iOS: `arrow.clockwise` means try again |
| 8 | Quick start names a button that doesn't exist | docs | Get best copy, Downloads, Review, Import, Play in Navidrome, Pair a phone | — |
| 9 | Error titles end in a full stop | both | One-sentence error lines lose the stop when they're a title (`asTitle`, `ErrorState.title`) | Apple: titles never end in a stop |
| 10 | Playlist: gem on Get, "Mitski 2018" | web | ↓ on Get as everywhere; "Mitski, 2018" | round 11's one symbol per action |

## Task grades

"A new person gets it done without help", 1–10, before → after. Combined is the mean of the two platforms.

| # | Task | Web | iPhone | Combined |
|---|---|---|---|---|
| 1 | Install and sign in, or first-run setup | 6 → 8 | 8 → 8 | 7 → 8 |
| 2 | Pair a phone | 8 → 8 | 8 → 8 | 8 → 8 |
| 3 | Search an artist, get a full album in the best quality | 7 → 8 | 8 → 8 | 7.5 → 8 |
| 4 | Watch it download, review and import it | 7 → 8 | 8 → 8 | 7.5 → 8 |
| 5 | Find it in the library and play it | 3 → 8 | 4 → 8 | 3.5 → 8 |
| 6 | Add something to the wishlist | 7 → 7 | 7 → 7 | 7 → 7 |
| 7 | Import a playlist | 8 → 8 | 8 → 8 | 8 → 8 |
| 8 | Soulseek: search, browse a person, message | 8 → 8 | 8 → 8 | 8 → 8 |
| 9 | Ask for an album as a non-admin | 2 → 8 | 5 → 8 | 3.5 → 8 |
| 10 | Change a setting, invite a person | 8 → 8 | 8 → 8 | 8 → 8 |
| 11 | Recover: server down, Soulseek offline, a failed download | 5 → 8 | 7 → 7 | 6 → 7.5 |
| | **Mean** | | | **6.73 → 7.86** |

## Screen grades, final state

Every screen the eleven tasks pass through, on the full rubric (**V**erbosity, **H**ierarchy, visual
**P**olish, **C**ontrols, **S**tates, **Co**nsistency, **Sp**eed). The rest keep their round 11 grades.

| Platform | Screen | V | H | P | C | S | Co | Sp | Overall |
|---|---|---|---|---|---|---|---|---|---|
| web | Sign in | 9 | 8 | 8 | 8 | 8 | 8 | 9 | 8.29 |
| web | First run (setup) | 8 | 8 | 7 | 8 | 8 | 8 | 8 | 7.86 |
| web | Pair a phone | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| web | Search start | 8 | 8 | 8 | 8 | 8 | 8 | 9 | 8.14 |
| web | Search results | 7 | 8 | 8 | 8 | 8 | 8 | 8 | 7.86 |
| web | Album | 9 | 9 | 8 | 9 | 8 | 8 | 8 | 8.43 |
| web | Release (a copy) | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8.00 |
| web | Downloads | 7 | 8 | 8 | 8 | 8 | 8 | 8 | 7.86 |
| web | Review | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8.00 |
| web | Wishlist | 9 | 8 | 8 | 7 | 8 | 8 | 8 | 8.00 |
| web | Playlist import | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8.00 |
| web | Soulseek | 8 | 7 | 8 | 8 | 8 | 8 | 8 | 7.86 |
| web | Soulseek person | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8.00 |
| web | Messages | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| web | Settings | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| web | People and Invite | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8.00 |
| web | Can't reach delune | 9 | 8 | 7 | 8 | 8 | 8 | 8 | 8.00 |
| iOS | Sign in | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Pairing | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Search start | 8 | 8 | 9 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Search results | 8 | 8 | 9 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Album (owned, ask) | 9 | 9 | 9 | 9 | 8 | 8 | 8 | 8.57 |
| iOS | Release sheet | 8 | 9 | 9 | 8 | 8 | 8 | 8 | 8.29 |
| iOS | Downloads | 8 | 8 | 9 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Review | 8 | 9 | 9 | 8 | 8 | 8 | 8 | 8.29 |
| iOS | Wishlist | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Playlist import | 8 | 8 | 9 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Soulseek | 8 | 7 | 8 | 8 | 8 | 8 | 8 | 7.86 |
| iOS | Soulseek person | 8 | 8 | 9 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | Settings | 9 | 8 | 8 | 8 | 8 | 8 | 8 | 8.14 |
| iOS | People and Invite | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8.00 |
| iOS | Offline (Downloads, Soulseek) | 8 | 7 | 8 | 8 | 7 | 8 | 8 | 7.71 |

Mean over 32 screens: **8.08**

## Left

- **Wishlist's only way in on the web is the bookmark beside Search** (task 6, 7/10). Apple Music shows its
  library's sections as rows; a labelled row on Search's start would help, but Search's start belongs to
  round 10's IA, so it stays.
- **iPhone offline Downloads says it twice**: the "Can't reach your server" capsule and the screen's own
  Can't reach your server with Try again. One should go; the capsule is shared by every tab.
- **"Downloading" can truncate** on a 390 phone row next to FLAC 16/44.1 and the track count.

## For Aidan

- **An approved album request (no copy picked) goes to the wishlist at any quality.** The server turns an
  approved request without a chosen copy into a wishlist item with `min_quality: Any` and no album, so it
  can bring back an MP3. With "FLAC only, full albums first" it should start a best-copy hunt for the album
  instead. That's a server behaviour change (the request's status would follow the hunt), so it's left for you.
- **Downloads order.** A new person who just pressed Get best copy has to scroll past Ready to check and
  Requests to find it under On the way. Round 5 chose "what needs you first" on purpose, so it stays.
- **Sharing switch at the top of the Soulseek tab** (round 10's decision): for a first-time admin, the first
  thing on Soulseek's People is a switch to share their whole library. It's right that it's there, but a
  new person meets it before they've searched.
- No change to tabs, the avatar-to-Profile sheet or the rail.

## Follow-ups

### Listener hunt controls (fix/listener-hunt-controls, after #171)

A listener (ask only, no search or download) saw Pick a copy, Get this one, Get anyway, Search again and Find
on Soulseek on their own hunts, and every one came back 403. Since #171 an admin gets the pick, so the
listener's row is now one status line in its colour: Being looked at (quiet), downloading, then Ready (green).
No buttons they'd be refused; Stop stays (it's their hunt). Admins see what they saw before.

| Platform | Screen | Verb | Hier | Polish | Ctrl | States | Cons | Speed | Mean |
|---|---|---|---|---|---|---|---|---|---|
| web | Downloads, listener (before) | 7 | 6 | 7 | 3 | 6 | 7 | 8 | 6.29 |
| web | Downloads, listener (after) | 9 | 8 | 8 | 9 | 8 | 8 | 8 | 8.29 |
| iOS | Downloads, listener (before) | 8 | 7 | 8 | 5 | 6 | 7 | 8 | 7.00 |
| iOS | Downloads, listener (after) | 9 | 8 | 8 | 9 | 8 | 8 | 8 | 8.29 |
| iOS | Hunt sheet, listener (before) | 7 | 6 | 8 | 2 | 6 | 7 | 8 | 6.29 |
| iOS | Hunt sheet, listener (after) | 9 | 8 | 8 | 9 | 8 | 8 | 8 | 8.29 |

Admin Downloads and hunt sheet: unchanged.
