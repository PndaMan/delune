# 0004 — One ordered quality key; match before quality

- **Status:** Accepted
- **Date:** 2026-09-15

## Context

"Highest quality" has to mean the same thing everywhere: Soulseek results,
streaming sources, files already in Navidrome, and the "better copy available"
check. Soulseek peers report quality inconsistently, and a perfect-quality folder
of the wrong edition is worse than a slightly lower-quality right one.

## Decision

**Quality** reduces to one integer, `Quality::rank()`:

1. Lossless beats lossy.
2. Among lossless files: bit depth, then sample rate (24/192 > 24/96 > 24/48 >
   24/44.1 > 16/44.1).
3. Among lossy files: bitrate adjusted for codec efficiency (Opus and AAC get credit
   over MP3).
4. A reported value beats the same value assumed; unknown bitrates are estimated
   from size and duration.

**Candidates** are sorted by, in order (full albums first, then highest quality;
changed 2026-12 from lossless-first, which let a FLAC fragment outrank a full album):

1. Complete folders before fragments, so a single 24/192 track can't outrank a
   complete CD-quality album. When the release's tracklist is known (a pasted
   Deezer or other album link, with MusicBrainz detail), "complete" means at least
   that many tracks: 11 of 12 is a fragment, a 15-track deluxe edition is complete.
   Only without a tracklist (typed searches, wishlist albums) does it fall back to
   60% of the search's median track count, which a search full of fragments can
   drag down. `FullRelease` in delune-core holds which of the two applies.
2. More tracks, capped at the release's track count (or that median), so 12 of 12
   beats 7 of 12 but a bonus-track edition doesn't beat the standard one on count
   alone.
3. `Quality::rank`: hi-res before CD quality before lossy, then exact resolution.
4. Consistent quality before mixed.
5. Availability: free upload slot, queue length, measured speed.

Ranking doesn't filter. Hunts and auto-downloads still take lossless only.

Search judges completeness by track count against the tracklist. Matching titles,
track numbers and durations (as hunts do with `album_check::assess`) is the next
step; on the web, folders whose titles match a pasted album's tracklist are already
lifted to the top before this ordering applies.

After download, files are decoded and spectrally checked. A suspected transcode is
flagged in review and the next candidate is offered.

## Consequences

- One tested function to change if the ordering ever needs to.
- Users who prefer 16-bit (smaller files, same audible result) need a setting that
  caps the preferred tier; planned for the settings screen.
- The ranking can't be fooled by a peer claiming 24/96 on an MP3, because
  verification runs before anything reaches review.
