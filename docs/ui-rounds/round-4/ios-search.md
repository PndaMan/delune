# Round 4: iPhone Search (2026-12-20)

Scope: iOS Search home, results, typeahead, running, nothing found, fixed typo, failed. Graded from
code first, then the CI `ios-screenshots`. Mean over these 7 screens **6.54 → 8.0**.

| Screen | Verb. | Hier. | Polish | Controls | States | Consist. | Speed | Overall | What changed |
|---|---|---|---|---|---|---|---|---|---|
| iOS Search home | 5→8 | 6→8 | 7→8 | 7→8 | 6→7 | 6→8 | 7→8 | 6→8 | Recent is a two-column grid of covers; library is one "1,284 albums" row; Soulseek only when it's down; no versions; one request, not two |
| iOS Search results | 6→8 | 7→8 | 7→8 | 7→8 | 7→8 | 7→8 | 7→8 | 7→8 | the album the words name leads as a big cover with Get best copy; "More by Radiohead"; copies are flat two-line rows (album and track count, quality and Ready on the right), no tier stripe, no repeated artist; songs after albums, no file size |
| iOS Search, typeahead | 7→8 | 7→8 | 7→8 | 8 | 7 | 7→8 | 8 | 7→8 | no "Artist" under the round picture; 48 pt art |
| iOS Search, running | 6→8 | 5→8 | 6→8 | 6→8 | 6→8 | 7→8 | 6→8 | 6→8 | the catalogue's album or artist shows straight away; the copies' place holds breathing rows; the moon is a small glyph by "Asking Soulseek…" |
| iOS Search, nothing found | 7→8 | 6→8 | 6→8 | 7→8 | 6→8 | 7→8 | 7→8 | 7→8 | albums the catalogue knows stay; "Nobody's sharing it right now" sits under On Soulseek; Keep looking is plain glass when Get best copy is on screen |
| iOS Search, fixed typo | 6→8 | 7→8 | 6→8 | 6→8 | 7→8 | 7→8 | 7→8 | 7→8 | "Fixed to … Undo" is a line at the top, not a capsule floating over the rows |
| iOS Search, failed | 6→8 | 5→8 | 6→8 | 7→8 | 6→7 | 6→8 | 7→8 | 6→8 | the error and Try again sit first under the hero, the albums below; full-screen moon only when nothing else is known |

## Changelog

- Search home: `SearchHome.swift`. Recent shows up to six tiles in a grid; artists are round
  pictures without an "Artist" caption. The five library count rows and the Server section are
  gone: one Library row opens Stats, and Soulseek shows as a red row only when it's offline or not set up.
- Results: `SearchResults.swift`. Hero: the catalogue album, else the artist, else a pasted
  link's album, else the words. "On Soulseek" with the moon and "13 releases" on the right
  replaces the status line under the title. Full albums before songs; "See all" for songs.
- Rows: `CandidateRow` and `SongRow` are flat with hairlines; no left tier stripe, no third
  line, no per-song size.
- Typeahead: `SearchView.swift`.

## Decisions taken

- Navidrome and delune versions leave Search; they're server facts, not search.
- When the catalogue names the album, copies by that artist drop the artist name.
- While Get best copy is on screen, an empty search doesn't add a second big button.

| Before | After |
|---|---|
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-home-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-home-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-results-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-results-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-running-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-running-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-nothing-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-nothing-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-fixed-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-fixed-after.png?raw=true) |
| ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-failed-before.png?raw=true) | ![](https://github.com/PndaMan/delune/blob/pr-assets/ui/round-4-ios-search/search-failed-after.png?raw=true) |

## Worst left

Home: the library row sits below six covers. Nothing found: the demo catalogue's unrelated
albums show under "Albums".
