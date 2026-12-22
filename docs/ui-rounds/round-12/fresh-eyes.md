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
