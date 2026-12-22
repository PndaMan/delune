# Round 11 leftovers (2026-12-22)

Leftovers from rounds 8 to 10 and #153, fixed in one PR. Measured on the CI simulator shots (402 pt wide).

| Fix | Before | After |
|---|---|---|
| iOS `/soulseek/users/<u>?copy=<folder>` | opened the person | pushes the shared album over the person (`SoulseekLink.copy`, `SoulseekRoute.sharedCopy`, `SharedCopyView`); back finds their shares, as on the web |
| iOS `SectionHeader` as a plain List's section header | its own 24 on top of the list's header inset: title to first section about 68 glyph to glyph | `SectionHeader(_, inList: true)` adds nothing on top: about 42 from the title, 40 from the last row's art to the next header; in stacks it stays `Spacing.group` |
| iOS Profile "Most played" | about 26 to the rows under it | `Spacing.l` plus the row's 12: about 40 |
| iOS Identify, finding the album | bare `ProgressView()` | the button's place as a pulsing skeleton |
| Web Downloads rows (jobs, requests, Best copies) | 80 (64 art on desktop, py-3) | 72 (56 art, `gap-inline py-2`); hunt sub-rows indent `pl-17` |
| Web Best copy | `mt-1.5`, `gap-3` | `mt-2`, `gap-inline`; its spinners were already the shared `Spinner` (#159) |

Baselines: spacing loses best-copy.tsx and hunts-section.tsx; the spinner baseline (feedback.test.ts) is empty.
Colour was already empty. Type-scale entries are all still above zero.

Completeness (`complete-from-tracklist`): wishlist album items with an artist and album look the release up on
Deezer (`wishlist::release_tracks`) and rank with `Candidate::rank_for`; "find another source" uses its hunt's
tracklist (unless guessed) or its wishlist item's release, else the stopped copy's file count as before. No
schema change.
