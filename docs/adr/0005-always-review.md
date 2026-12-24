# 0005 — Every import is reviewed

- **Status:** Accepted
- **Date:** 2026-09-15

## Context

Automated music tools fail quietly: wrong editions, missing tracks, bad tags, fake
lossless files. Once those land in a shared library they're hard to notice and
tedious to clean up. delune is used by small groups (friends and family) sharing one
Navidrome library, where one person's mistake affects everyone.

## Decision

- **Nothing moves into the library without explicit approval.** There is no
  auto-import mode in v1.
- **The requester reviews their own downloads.** The review screen shows tracklist
  matching, quality per file, verification results, final tags, artwork, lyrics and
  resulting file paths.
- **Admins can require a second approval.** When enabled, approved jobs wait in the
  admin inbox as well.
- **Navidrome accounts are delune accounts.** Navidrome admins are delune admins, so
  there's no separate user management.

## Consequences

- Imports are slower than fully automatic tools, by design.
- The review screen is the most important screen in the product and must make
  problems obvious at a glance, in both the web UI and the TUI.
- Automation features (watchlist, followed artists, quality upgrades) produce review
  items, not imports, so they stay safe to leave running.

## Amendment (2026-12-17): music people add themselves

- An upload (web or iPhone) goes straight into the library when its uploader may
  approve imports, or has "Import without approval" (`skip_approval`), and nothing
  about it needs a look. Everyone else's waits in Review.
- Either way it's held to what delune would share on Soulseek: the whole album, its
  tracklist found, lossless only, plus the usual checks, naming, artwork and lyrics.
  Anything short of that waits in Review, where someone can accept what's wrong.

## Amendment (2026-12-24): what already imports itself, and what heals itself

- Since 6ee4b74c (2026-09-16), a clean lossless download imports itself when whoever
  started it may approve imports (an admin, or anyone with the approve permission).
  Clean means nothing blocks it, nothing conflicts with the library, no file has a
  problem or looks like a transcode, and every file is lossless (`review.rs`,
  `auto_import` and `imports_itself`). This covers automation an approver started too
  (watchlist, followed artists, quality upgrades, album hunts). Everyone else's
  downloads, and anything flagged or lossy, still wait in Review, so for them
  automation still produces review items, not imports.
- A download that resumes by itself after its sharer comes back ends the same way: in
  Review, or importing itself only under the rule above.
- Library maintenance that runs by itself (split albums joining, blank tags filling in)
  isn't an import. It changes tags of files already in the library, keeps the old tags
  in a trash batch first, and Undo in Recent changes puts them back.
