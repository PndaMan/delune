// Writes fixtures/matching/{albums,tracks,oracle}.json: the cases every matcher (server, web, iOS)
// must agree on. Made-up names only; the repo is public.
//
//   bun scripts/matching-fixtures.ts
//
// A case's `same`/`owned` is what a person means. "Unsure" is never a match: a missed
// mark is fine, a wrong "In library" isn't.

import { writeFileSync } from "node:fs"
import { join } from "node:path"

import * as main from "../web/src/lib/track-name.main"

type Album = { artist: string; title: string }
type AlbumCase = { id: string; a: Album; b: Album; same: boolean }

const ARTISTS = [
  "Velvet Harbor",
  "Mira Okonkwo",
  "Zoë Kraal",
  "The Lantern Choir",
  "Salt & Ember",
  "Jonás Pell",
  "Quiet Orbit",
  "Ilse Brandvold",
  "The Tin Lantern Club",
  "Nadia Fern",
]
const TITLES = [
  "Glass Hours",
  "Northern Static",
  "Café Brindle",
  "Brass Wicks",
  "Kettles & Kites",
  "Hullo, Kestrel!",
  "Don't Fold Now",
  "Copper Weather",
  "Sundial",
  "Velvet Noon",
]

const strip = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "")
const wide = (s: string) =>
  [...s].map((c) => (c >= "!" && c <= "~" ? String.fromCharCode(c.charCodeAt(0) + 0xfee0) : c === " " ? "　" : c)).join("")

/** Spellings of the same album: [name, artist change, title change]. */
const SAME: [string, (a: string) => string, (t: string) => string][] = [
  ["exact", (a) => a, (t) => t],
  ["upper", (a) => a.toUpperCase(), (t) => t.toUpperCase()],
  ["lower", (a) => a.toLowerCase(), (t) => t.toLowerCase()],
  ["no-accents", strip, strip],
  ["decomposed", (a) => a.normalize("NFD"), (t) => t.normalize("NFD")],
  ["full-width", wide, wide],
  ["no-punctuation", (a) => a.replace(/[^\p{L}\p{N}& ]/gu, ""), (t) => t.replace(/[^\p{L}\p{N}& ]/gu, "")],
  ["and", (a) => a.replace(/&/g, "and"), (t) => t.replace(/&/g, "and")],
  ["the", (a) => a.replace(/^The /, ""), (t) => t],
  ["feat", (a) => `${a} feat. Bo Rix`, (t) => t],
  ["ft", (a) => `${a} ft. Bo Rix`, (t) => t],
  ["featuring", (a) => `${a} featuring Bo Rix`, (t) => t],
  ["feat-brackets", (a) => `${a} (feat. Bo Rix)`, (t) => t],
  ["title-feat", (a) => a, (t) => `${t} (feat. Bo Rix)`],
  ["deluxe", (a) => a, (t) => `${t} (Deluxe)`],
  ["deluxe-edition", (a) => a, (t) => `${t} (Deluxe Edition)`],
  ["super-deluxe", (a) => a, (t) => `${t} [Super Deluxe Edition]`],
  ["remastered", (a) => a, (t) => `${t} (Remastered)`],
  ["year-remaster", (a) => a, (t) => `${t} (2019 Remaster)`],
  ["dash-remaster", (a) => a, (t) => `${t} - Remastered 2009`],
  ["explicit", (a) => a, (t) => `${t} [Explicit]`],
  ["clean", (a) => a, (t) => `${t} (Clean)`],
  ["year", (a) => a, (t) => `${t} (2004)`],
  ["year-square", (a) => a, (t) => `${t} [1998]`],
  ["dash-year", (a) => a, (t) => `${t} - 2011`],
  ["anniversary", (a) => a, (t) => `${t} (10th Anniversary Edition)`],
  ["expanded", (a) => a, (t) => `${t} (Expanded Edition)`],
  ["hires", (a) => a, (t) => `${t} [24bit 96kHz]`],
  ["flac", (a) => a, (t) => `${t} [FLAC]`],
  ["ep", (a) => a, (t) => `${t} - EP`],
  ["disc-1", (a) => a, (t) => `${t} (Disc 1)`],
  ["disc-2", (a) => a, (t) => `${t} [Disc 2]`],
  ["cd-2", (a) => a, (t) => `${t} (CD2)`],
  ["dash-disc", (a) => a, (t) => `${t} - Disc 2`],
  ["cd1-bare", (a) => a, (t) => `${t} CD1`],
  ["cd-space-2", (a) => a, (t) => `${t} CD 2`],
  ["disc2-bare", (a) => a, (t) => `${t} Disc2`],
  ["dash-cd1", (a) => a, (t) => `${t} - CD1`],
  ["24-96", (a) => a, (t) => `${t} [24-96]`],
  ["bare-flac", (a) => a, (t) => `${t} FLAC`],
  ["dash-web", (a) => a, (t) => `${t} - WEB`],
  ["full-width-deluxe", (a) => a, (t) => `${t}（Deluxe）`],
]

/** Other releases, or another artist's: never the same album. */
const OTHER: [string, (a: string) => string, (t: string) => string][] = [
  ["live", (a) => a, (t) => `${t} (Live)`],
  ["remixes", (a) => a, (t) => `${t} (Remixes)`],
  ["instrumentals", (a) => a, (t) => `${t} (Instrumentals)`],
  ["acoustic", (a) => a, (t) => `${t} (Acoustic)`],
  ["demos", (a) => a, (t) => `${t} (Demos)`],
  ["vol-2", (a) => a, (t) => `${t} Vol. 2`],
  ["part-2", (a) => a, (t) => `${t} (Part 2)`],
  ["sequel", (a) => a, (t) => `${t} II`],
  ["number", (a) => a, (t) => `${t} 2`],
  ["opus", (a) => a, (t) => `${t} Opus`],
  ["web-word", (a) => a, (t) => `${t} Web`],
  ["bit-word", (a) => a, (t) => `${t} 8bit`],
  ["bare-rate", (a) => a, (t) => `${t} 24-96`],
  ["disco", (a) => a, (t) => `${t} Disco`],
  ["bare-cd", (a) => a, (t) => `${t} CD`],
  ["longer-title", (a) => a, (t) => `${t} Revisited`],
  ["other-artist", (a) => `${a.replace(/^The /, "")} Tribute Band`, (t) => t],
  ["other-artist-prefix", (a) => `Neo ${a}`, (t) => t],
  ["shorter-artist", (a) => a.split(" ").slice(0, -1).join(" ") || "Someone", (t) => t],
  ["no-artist", () => "", (t) => t],
  ["other-title", (a) => a, (t) => `${t.split(" ")[0]} Parade`],
]

const albums: AlbumCase[] = []
ARTISTS.forEach((artist, i) => {
  const title = TITLES[i]
  const a = { artist, title }
  for (const [name, fa, ft] of SAME) {
    const b = { artist: fa(artist), title: ft(title) }
    if (name === "the" && b.artist === artist) continue
    if (name === "and" && b.artist === artist && b.title === title) continue
    albums.push({ id: `${i}-${name}`, a, b, same: true })
  }
  for (const [name, fa, ft] of OTHER) albums.push({ id: `${i}-${name}`, a, b: { artist: fa(artist), title: ft(title) }, same: false })
  // Both sides labelled: still the same album.
  albums.push({ id: `${i}-both-labelled`, a: { artist, title: `${title} (Deluxe)` }, b: { artist, title: `${title} [2019 Remaster]` }, same: true })
  // The two halves of an album split across two folders.
  albums.push({ id: `${i}-split-folders`, a: { artist, title: `${title} (Disc 1)` }, b: { artist, title: `${title} (Disc 2)` }, same: true })
})

const extra: AlbumCase[] = [
  // Compilations.
  { id: "va-aliases", a: { artist: "Various Artists", title: "Summer Static" }, b: { artist: "VA", title: "Summer Static" }, same: true },
  { id: "va-various", a: { artist: "Various", title: "Summer Static" }, b: { artist: "Various Artists", title: "Summer Static" }, same: true },
  { id: "va-dots", a: { artist: "V.A.", title: "Summer Static" }, b: { artist: "Various Artists", title: "Summer Static (Deluxe)" }, same: true },
  { id: "va-other-title", a: { artist: "Various Artists", title: "Summer Static" }, b: { artist: "Various Artists", title: "Summer Static 2" }, same: false },
  { id: "va-not-an-artist", a: { artist: "Various Artists", title: "Glass Hours" }, b: { artist: "Velvet Harbor", title: "Glass Hours" }, same: false },
  // Same title, different artists.
  { id: "same-title-1", a: { artist: "Quiet Orbit", title: "Greatest Hits" }, b: { artist: "Nadia Fern", title: "Greatest Hits" }, same: false },
  { id: "same-title-2", a: { artist: "Mira Okonkwo", title: "Untitled" }, b: { artist: "Mira Okonkwa", title: "Untitled" }, same: false },
  { id: "same-title-3", a: { artist: "Ilse Brandvold", title: "Home" }, b: { artist: "Ilse", title: "Home" }, same: false },
  { id: "same-title-the", a: { artist: "The Band", title: "Home" }, b: { artist: "Band Of Ilse", title: "Home" }, same: false },
  // Leading "The" in a title is part of it.
  { id: "title-the", a: { artist: "Quiet Orbit", title: "The End" }, b: { artist: "Quiet Orbit", title: "End" }, same: false },
  // Featured artists in brackets, "with", commas.
  { id: "with-band", a: { artist: "Nadia Fern with the Owls", title: "Sundial" }, b: { artist: "Nadia Fern", title: "Sundial" }, same: false },
  { id: "comma-duo", a: { artist: "Nadia Fern, Bo Rix", title: "Sundial" }, b: { artist: "Nadia Fern", title: "Sundial" }, same: false },
  { id: "title-with", a: { artist: "Nadia Fern", title: "Songs (With Love)" }, b: { artist: "Nadia Fern", title: "Songs" }, same: false },
  // A single and the album named after it.
  { id: "single-label", a: { artist: "Velvet Harbor", title: "Glass Hours - Single" }, b: { artist: "Velvet Harbor", title: "Glass Hours" }, same: true },
  { id: "single-vs-longer-album", a: { artist: "Velvet Harbor", title: "Glass Hours - Single" }, b: { artist: "Velvet Harbor", title: "Glass Hours and Other Songs" }, same: false },
  // Titles that are only digits, or another script.
  { id: "digits", a: { artist: "Quiet Orbit", title: "2041" }, b: { artist: "Quiet Orbit", title: "２０４１" }, same: true },
  { id: "digits-other", a: { artist: "Quiet Orbit", title: "2041" }, b: { artist: "Quiet Orbit", title: "2042" }, same: false },
  { id: "kana", a: { artist: "みなと", title: "ひかり" }, b: { artist: "みなと", title: "ひかり (Deluxe)" }, same: true },
  { id: "kana-other", a: { artist: "みなと", title: "ひかり" }, b: { artist: "みなと", title: "かぜ" }, same: false },
  { id: "kana-voiced", a: { artist: "みなと", title: "ひかり" }, b: { artist: "みなと", title: "ひがり" }, same: false },
  { id: "kana-voiced-decomposed", a: { artist: "みなと", title: "ひがり" }, b: { artist: "みなと", title: "ひか\u3099り" }, same: true },
  { id: "kana-artist-voiced", a: { artist: "みなと", title: "ひかり" }, b: { artist: "みなど", title: "ひかり" }, same: false },
  { id: "empty", a: { artist: "", title: "" }, b: { artist: "", title: "" }, same: false },
  { id: "punctuation-only", a: { artist: "Quiet Orbit", title: "?!" }, b: { artist: "Quiet Orbit", title: "..." }, same: false },
]
albums.push(...extra)

// --- Tracks: a library song against a shared file -----------------------------------------

/** `artist` and `album` name the library album when it isn't the table's (a compilation). */
type TrackCase = { id: string; library: string; file: string; owned: boolean; artist?: string; album?: string }

const SONGS = [
  "Glass Hours",
  "Northern Static",
  "Café Brindle",
  "Salt & Ember",
  "Hullo, Kestrel!",
  "Don't Fold Now",
  "Copper Weather",
  "Velvet Noon",
  "Paper Moon Waltz",
  "Seventeen Lanterns",
]

/** The library album every song case is checked against: its artist and title can be in a file's name. */
const CONTEXT = { artist: "Velvet Harbor", album: "Glass Hours" }

/** Every common way a shared file is named. */
const FILES: [string, (title: string) => string][] = [
  ["plain", (t) => `${t}.flac`],
  ["numbered", (t) => `03 - ${t}.flac`],
  ["dotted", (t) => `03. ${t}.flac`],
  ["spaced", (t) => `03 ${t}.flac`],
  ["one-digit", (t) => `3 - ${t}.flac`],
  ["disc", (t) => `2-03 ${t}.flac`],
  ["disc-dot", (t) => `2.03 ${t}.flac`],
  ["vinyl", (t) => `A3 ${t}.flac`],
  ["full-name", (t) => `Velvet Harbor - Glass Hours - 03 - ${t}.flac`],
  ["artist-number", (t) => `Velvet Harbor - 03 - ${t}.flac`],
  ["number-artist", (t) => `03 - Velvet Harbor - ${t}.flac`],
  ["number-album", (t) => `03 - Glass Hours - ${t}.flac`],
  ["number-artist-album", (t) => `03 - Velvet Harbor - Glass Hours - ${t}.flac`],
  ["artist-title", (t) => `Velvet Harbor - ${t}.flac`],
  ["underscores", (t) => `03_${t.replace(/ /g, "_")}.flac`],
  ["scene", (t) => `03-velvet_harbor-${t.toLowerCase().replace(/ /g, "_")}.flac`],
  ["mp3", (t) => `03 - ${t}.MP3`],
  ["en-dash", (t) => `03 – ${t}.flac`],
  ["em-dash", (t) => `03 — ${t}.flac`],
  ["en-dash-artist", (t) => `03 – Velvet Harbor – ${t}.flac`],
  ["number-the-artist", (t) => `03 - The Velvet Harbor - ${t}.flac`],
  ["paren-number", (t) => `(03) ${t}.flac`],
  ["square-number", (t) => `[03] ${t}.flac`],
  ["square-number-dash", (t) => `[03] - ${t}.flac`],
  ["title-artist", (t) => `03 ${t} - Velvet Harbor.flac`],
  ["number-title-artist", (t) => `03 - ${t} - Velvet Harbor.flac`],
  ["number-guest", (t) => `03 - Mira Okonkwo - ${t}.flac`],
  ["number-va", (t) => `03 - VA - ${t}.flac`],
]

const SAME_SONG: [string, (t: string) => string][] = [
  ["exact", (t) => t],
  ["upper", (t) => t.toUpperCase()],
  ["no-accents", strip],
  ["and", (t) => t.replace(/&/g, "and")],
  ["no-punctuation", (t) => t.replace(/[^\p{L}\p{N}& ]/gu, "")],
  ["feat", (t) => `${t} (feat. Bo Rix)`],
  ["ft-square", (t) => `${t} [ft. Bo Rix]`],
  ["feat-bare", (t) => `${t} feat. Bo Rix`],
  ["with-artist", (t) => `${t} (with Velvet Harbor)`],
  ["with", (t) => `${t} (with Bo Rix)`],
  ["with-two", (t) => `${t} (with Bo Rix & Mira Okonkwo)`],
  ["remastered", (t) => `${t} (Remastered)`],
  ["remaster-year", (t) => `${t} (2011 Remaster)`],
  ["dash-remaster", (t) => `${t} - 2011 Remaster`],
  ["explicit", (t) => `${t} [Explicit]`],
  ["bonus", (t) => `${t} (Bonus Track)`],
  ["album-version", (t) => `${t} (Album Version)`],
  ["mono", (t) => `${t} (Mono)`],
  ["from-film", (t) => `${t} (From "Paper Ships")`],
  ["from-square", (t) => `${t} [From the Film "Paper Ships"]`],
  ["from-dash", (t) => `${t} - From "Paper Ships"`],
  ["taken-from", (t) => `${t} (Taken from "Paper Ships")`],
]

const OTHER_SONG: [string, (t: string) => string][] = [
  ["remix", (t) => `${t} (Remix)`],
  ["named-remix", (t) => `${t} (Bo Rix Remix)`],
  ["live", (t) => `${t} (Live)`],
  ["dash-live", (t) => `${t} - Live`],
  ["acoustic", (t) => `${t} (Acoustic)`],
  ["instrumental", (t) => `${t} (Instrumental)`],
  ["demo", (t) => `${t} (Demo)`],
  ["extended", (t) => `${t} (Extended Mix)`],
  ["radio-edit", (t) => `${t} (Radio Edit)`],
  ["longer", (t) => `${t} Again`],
  ["reprise", (t) => `${t} (Reprise)`],
  ["with-group", (t) => `${t} (with the Bo Rix Trio)`],
]

const tracks: TrackCase[] = []
SONGS.forEach((song, i) => {
  for (const [form, file] of FILES) {
    for (const [name, change] of SAME_SONG) {
      tracks.push({ id: `${i}-${form}-${name}`, library: song, file: file(change(song)), owned: true })
    }
    for (const [name, change] of OTHER_SONG) {
      tracks.push({ id: `${i}-${form}-${name}`, library: song, file: file(change(song)), owned: false })
    }
  }
  // The library's copy has the label, the file doesn't.
  tracks.push({ id: `${i}-library-labelled`, library: `${song} (Remastered)`, file: `01 ${song}.flac`, owned: true })
  // The library's copy says where it's from (a film), the file doesn't.
  tracks.push({ id: `${i}-library-from`, library: `${song} (From "Paper Ships")`, file: `01 ${song}.flac`, owned: true })
  // The library has the remix; the file is the original.
  tracks.push({ id: `${i}-library-remix`, library: `${song} (Remix)`, file: `01 ${song}.flac`, owned: false })
})

const extraTracks: TrackCase[] = [
  { id: "prefix-word-1", library: "Night", file: "01 Nightmare.flac", owned: false },
  { id: "prefix-word-2", library: "Glow", file: "01 Glowing.flac", owned: false },
  { id: "prefix-word-3", library: "Homeward", file: "01 Home.flac", owned: false },
  // A plain extra word is another song: "Northern Flares" isn't "Flares".
  { id: "suffix-word", library: "Flares", file: "01 Northern Flares.flac", owned: false },
  { id: "prefix-word", library: "Harbor Rain", file: "01 Rain.flac", owned: false },
  { id: "dash-word", library: "Love", file: "01 Love - Song.flac", owned: false },
  { id: "dash-part", library: "Glass Hours", file: "07 Glass Hours - Part 2.flac", owned: false },
  { id: "underscore-part", library: "Glass Hours", file: "06 Glass Hours_ Part 2.flac", owned: false },
  { id: "scene-tail", library: "Glass Hours", file: "01-velvet_harbor-glass_hours-pt2.flac", owned: false },
  { id: "scene-word", library: "Love", file: "01-velvet_harbor-love-song.flac", owned: false },
  { id: "skit", library: "Intro", file: "01 Intro (Skit).flac", owned: false },
  { id: "part-numbers", library: "Tide, Pt. 1", file: "01 Tide, Pt. 2.flac", owned: false },
  { id: "track-numbers", library: "Track 1", file: "02 Track 2.flac", owned: false },
  { id: "intro-outro", library: "Intro", file: "01 Outro.flac", owned: false },
  { id: "full-width", library: "Neon Larch", file: "01 ＮＥＯＮ ＬＡＲＣＨ.flac", owned: true },
  { id: "kana", library: "ひかり", file: "01 ひかり.flac", owned: true },
  { id: "kana-other", library: "ひかり", file: "01 かぜ.flac", owned: false },
  { id: "underscores", library: "Glass Hours", file: "03_Glass_Hours.flac", owned: true },
  // The judge's probe: the album's artist between the number and the title.
  { id: "judge-number-artist", library: "Song Title", file: "01 - Velvet Harbor - Song Title.flac", owned: true },
  { id: "number-artist-lower", library: "Song Title", file: "01 - velvet harbor - Song Title.flac", owned: true },
  { id: "number-artist-label-only", library: "Velvet Harbor", file: "01 - Velvet Harbor - 2011 Remaster.flac", owned: true },
  // Voiced kana are other letters: が isn't か.
  { id: "kana-voiced", library: "かぜ", file: "01 がぜ.flac", owned: false },
  { id: "kana-voiced-decomposed", library: "がぜ", file: "01 か\u3099ぜ.flac", owned: true },
  { id: "kana-semi-voiced", library: "ハト", file: "01 パト.flac", owned: false },
  { id: "kana-semi-voiced-decomposed", library: "パト", file: "01 ハ\u309aト.flac", owned: true },
  { id: "not-audio", library: "Glass Hours", file: "Glass Hours.jpg", owned: false },
]
tracks.push(...extraTracks)

/** A Various Artists album: each file names its own artist, on either side of the title. */
const COMPILATION = { artist: "Various Artists", album: "Night Market Mix" }
const GUESTS = ["Other Guy", "Mira Okonkwo", "Zoë Kraal", "The Lantern Choir", "Salt & Ember", "VA", "Various Artists"]
const COMPILATION_FILES: [string, (artist: string, title: string) => string][] = [
  ["number-artist", (a, t) => `01 - ${a} - ${t}.flac`],
  ["number-artist-en", (a, t) => `01 – ${a} – ${t}.flac`],
  ["number-artist-em", (a, t) => `01 — ${a} — ${t}.flac`],
  ["artist-number", (a, t) => `${a} - 01 - ${t}.flac`],
  ["number-title-artist", (a, t) => `01 - ${t} - ${a}.flac`],
  ["spaced-title-artist", (a, t) => `01 ${t} - ${a}.flac`],
  ["paren-artist", (a, t) => `(01) ${a} - ${t}.flac`],
  ["square-artist", (a, t) => `[01] ${a} - ${t}.flac`],
  ["full-name", (a, t) => `Various Artists - Night Market Mix - 01 - ${a} - ${t}.flac`],
  ["disc-artist", (a, t) => `2-01 ${a} - ${t}.flac`],
]
const COMPILATION_OTHER: [string, (t: string) => string, string][] = [
  ["longer", (t) => `${t.replace(/[^\p{L}\p{N}]+$/u, "")}mare`, ""],
  ["live", (t) => `${t} - Live`, ""],
  ["remix", (t) => `${t} (Remix)`, ""],
  ["again", (t) => `${t} Again`, ""],
]
SONGS.forEach((song, i) => {
  GUESTS.forEach((guest, g) => {
    // A song named after the artist who sings it can't be told apart in "01 - Name - Name Again".
    if (song === guest) return
    for (const [form, file] of COMPILATION_FILES) {
      const base = { ...COMPILATION, library: song }
      // After the title, only a name the context knows is an artist: "01 Title - Other Guy" could
      // be the song "Title - Other Guy". A missed mark over a wrong one.
      const owned = !form.endsWith("title-artist") || guest === "Various Artists"
      tracks.push({ ...base, id: `va-${i}-${g}-${form}`, file: file(guest, song), owned })
      tracks.push({ ...base, id: `va-${i}-${g}-${form}-feat`, file: file(guest, `${song} (feat. Bo Rix)`), owned })
      for (const [name, change] of COMPILATION_OTHER) {
        tracks.push({ ...base, id: `va-${i}-${g}-${form}-${name}`, file: file(guest, change(song)), owned: false })
      }
    }
  })
})
tracks.push(
  // The judge's probes.
  { ...COMPILATION, id: "va-other-guy", library: "Song Title", file: "01 - Other Guy - Song Title.flac", owned: true },
  { ...COMPILATION, id: "va-va", library: "Song Title", file: "01 - VA - Song Title.flac", owned: true },
  { id: "the-artist", library: "Song Title", file: "01 - The Velvet Harbor - Song Title.flac", owned: true },
  { id: "paren-number", library: "Song Title", file: "(01) Song Title.flac", owned: true },
  { id: "square-number", library: "Song Title", file: "[01] Song Title.flac", owned: true },
  { id: "title-then-artist", library: "Song Title", file: "01 Song Title - Velvet Harbor.flac", owned: true },
  { id: "en-dash", library: "Song Title", file: "01 – Velvet Harbor – Song Title.flac", owned: true },
  { id: "em-dash", library: "Song Title", file: "01 — Velvet Harbor — Song Title.flac", owned: true },
  // Never by a part of the name.
  { ...COMPILATION, id: "va-night", library: "Night", file: "01 - Other Guy - Nightmare.flac", owned: false },
  { ...COMPILATION, id: "va-night-after", library: "Night", file: "01 Nightmare - Other Guy.flac", owned: false },
  { ...COMPILATION, id: "va-flares", library: "Flares", file: "01 - Other Guy - Northern Flares.flac", owned: false },
  { ...COMPILATION, id: "va-live-middle", library: "Song Title", file: "01 Song Title - Live - Other Guy.flac", owned: false },
  // The third judge's probes: decorations main's looser match let through.
  { id: "judge3-24-96", library: "Glass Hours", file: "01 - Glass Hours [24-96].flac", owned: true },
  { id: "judge3-24bit-96khz", library: "Glass Hours", file: "01 - Glass Hours [24bit-96kHz].flac", owned: true },
  { id: "judge3-24bit", library: "Glass Hours", file: "01 - Glass Hours (24bit).flac", owned: true },
  { id: "judge3-flac", library: "Glass Hours", file: "01 - Glass Hours [FLAC].flac", owned: true },
  { id: "judge3-320", library: "Glass Hours", file: "01 - Glass Hours (320kbps).flac", owned: true },
  { id: "judge3-hq", library: "Glass Hours", file: "01 - Glass Hours [HQ].flac", owned: true },
  { id: "judge3-hi-res", library: "Glass Hours", file: "01 - Glass Hours (Hi-Res).flac", owned: true },
  { id: "judge3-year", library: "Glass Hours", file: "01 - Glass Hours (2011).flac", owned: true },
  { id: "judge3-year-square", library: "Glass Hours", file: "01 - Glass Hours [2011].flac", owned: true },
  { id: "judge3-remastered-24-96", library: "Glass Hours", file: "01 - Glass Hours (Remastered) [24-96].flac", owned: true },
  { id: "judge3-dash-remaster-24-96", library: "Glass Hours", file: "01 - Glass Hours - 2011 Remaster [24-96].flac", owned: true },
  { id: "judge3-24-bit-remaster", library: "Glass Hours", file: "01 - Glass Hours - 24 Bit Remaster.flac", owned: true },
  { id: "judge3-library-year", library: "Glass Hours (2011)", file: "01 - Glass Hours.flac", owned: true },
  { id: "judge3-library-24-bit", library: "Glass Hours - 24-Bit Remaster", file: "01 - Glass Hours.flac", owned: true },
  { id: "judge3-library-artist", library: "Velvet Harbor - Glass Hours", file: "01 - Glass Hours.flac", owned: true },
  { id: "judge3-underscore", library: "Glass Hours", file: "01 Velvet Harbor_Glass Hours.flac", owned: true },
  { id: "judge3-tight-en-dash", library: "Glass Hours", file: "01–Glass Hours.flac", owned: true },
  { id: "quality-not-title", library: "Glass Hours", file: "01 - Glass Hours (Live) [FLAC].flac", owned: false },
  // The fourth judge's probes: tags and shapes nobody listed, owned by main's tolerant match.
  ...[
    "01 - Glass Hours [E].flac",
    "01 - Glass Hours (E).flac",
    "01 - Glass Hours {Explicit}.flac",
    "01 - Glass Hours (Official Audio).flac",
    "01 - Glass Hours (Official Video).flac",
    "01 - Glass Hours (Mastered for iTunes).flac",
    "01 - Glass Hours (Vinyl Rip).flac",
    "01 - Glass Hours [SACD].flac",
    "01 - Glass Hours [CAT-0123].flac",
    "01 - Glass Hours (Hidden Track).flac",
    "01 - Glass Hours (Deluxe).flac",
    "01 - Glass Hours (Single).flac",
    "01 - Glass Hours - Single.flac",
    "01 - Glass Hours ft Bo Rix.flac",
    "Track01 Glass Hours.flac",
    "D1-01 Glass Hours.flac",
    "[ABC-123] 01 Glass Hours.flac",
    "01 - Glass Hours (Velvet Harbor).flac",
  ].map((file, i): TrackCase => ({ id: `judge4-${i}`, library: "Glass Hours", file, owned: true })),
  { id: "judge4-library-e", library: "Glass Hours [E]", file: "01 - Glass Hours.flac", owned: true },
  { id: "judge4-library-single", library: "Glass Hours (Single)", file: "01 - Glass Hours.flac", owned: true },
  // Each reviewed mistake of main's tolerant match, on its own.
  { id: "rule-inside-a-word", library: "Night", file: "01 Nightmare [E].flac", owned: false },
  { id: "rule-inside-a-word-library", library: "Nightmare", file: "01 Night.flac", owned: false },
  { id: "rule-again", library: "Glass Hours", file: "01 Glass Hours Again [E].flac", owned: false },
  { id: "rule-again-library", library: "Glass Hours Again", file: "01 Glass Hours.flac", owned: false },
  { id: "rule-pt", library: "Glass Hours", file: "01 Glass Hours Pt. 2.flac", owned: false },
  { id: "rule-part", library: "Glass Hours", file: "01 Glass Hours, Part 2.flac", owned: false },
  { id: "rule-part-library", library: "Glass Hours, Part II", file: "01 Glass Hours.flac", owned: false },
  { id: "rule-reprise", library: "Glass Hours", file: "01 Glass Hours (Reprise).flac", owned: false },
  { id: "rule-interlude", library: "Glass Hours", file: "01 Glass Hours (Interlude).flac", owned: false },
  { id: "rule-remix", library: "Glass Hours", file: "01 Glass Hours (Bo Rix Remix) [E].flac", owned: false },
  { id: "rule-live", library: "Glass Hours", file: "01 Glass Hours (Live) [E].flac", owned: false },
  { id: "rule-acoustic", library: "Glass Hours", file: "01 Glass Hours [Acoustic].flac", owned: false },
  { id: "rule-demo", library: "Glass Hours", file: "01 Glass Hours - Demo.flac", owned: false },
  { id: "rule-instrumental", library: "Glass Hours", file: "01 Glass Hours (Instrumental).flac", owned: false },
  { id: "rule-live-library", library: "Glass Hours (Live)", file: "01 Glass Hours [E].flac", owned: false },
  // Folding: Latin accents go, marks of other scripts stay.
  { id: "fold-latin", library: "Café Brindle", file: "01 CAFE BRINDLE [E].flac", owned: true },
  { id: "fold-full-width-loose", library: "Neon Larch", file: "01 ＮＥＯＮ ＬＡＲＣＨ [E].flac", owned: true },
  { id: "fold-cyrillic", library: "Зимний сад", file: "01 Зимний сад.flac", owned: true },
  { id: "fold-cyrillic-tag", library: "Зимний сад", file: "01 Зимний сад [E].flac", owned: true },
  { id: "fold-cyrillic-short-i", library: "Йод", file: "01 Иод.flac", owned: false },
  { id: "fold-cyrillic-decomposed", library: "Йод", file: "01 И\u0306од.flac", owned: true },
  { id: "fold-cyrillic-yo", library: "Ёлка", file: "01 Е\u0308лка.flac", owned: true },
  { id: "fold-greek", library: "Ανεμος", file: "01 ΑΝΕΜΟΣ.flac", owned: true },
  { id: "fold-kana-tag", library: "かぜ", file: "01 がぜ [E].flac", owned: false },
  // A title with a number of its own.
  { id: "number-title", library: "99 Lanterns", file: "99 Lanterns.flac", owned: true },
  { id: "numbered-number-title", library: "99 Lanterns", file: "01 - 99 Lanterns.flac", owned: true },
)

/** Whole folders against a library album: duplicate titles count once each. */
type FolderCase = { id: string; library: string[]; files: string[]; missing: string[] }
const folders: FolderCase[] = [
  {
    id: "two-intros-one-owned",
    library: ["Intro", "Glass Hours"],
    files: ["1-01 Intro.flac", "1-02 Glass Hours.flac", "2-01 Intro.flac"],
    missing: ["2-01 Intro.flac"],
  },
  {
    id: "two-intros-both-owned",
    library: ["Intro", "Glass Hours", "Intro"],
    files: ["1-01 Intro.flac", "1-02 Glass Hours.flac", "2-01 Intro.flac"],
    missing: [],
  },
  {
    id: "one-file-two-library",
    library: ["Intro", "Intro"],
    files: ["01 Intro.flac"],
    missing: [],
  },
  {
    id: "remix-beside-original",
    library: ["Glass Hours"],
    files: ["01 Glass Hours.flac", "02 Glass Hours (Remix).flac"],
    missing: ["02 Glass Hours (Remix).flac"],
  },
  {
    id: "disc-two-folder",
    library: ["Glass Hours", "Northern Static", "Sundial", "Velvet Noon"],
    files: ["01 Sundial.flac", "02 Velvet Noon.flac"],
    missing: [],
  },
  // "06 Glass Hours" is the song; "07 Glass Hours - Pt. 2" isn't, whichever comes first.
  {
    id: "part-two-after-the-song",
    library: ["Glass Hours"],
    files: ["06 Glass Hours.flac", "07 Glass Hours - Pt. 2.flac"],
    missing: ["07 Glass Hours - Pt. 2.flac"],
  },
  {
    id: "part-two-before-the-song",
    library: ["Glass Hours"],
    files: ["07 Glass Hours - Pt. 2.flac", "06 Glass Hours.flac"],
    missing: ["07 Glass Hours - Pt. 2.flac"],
  },
  // A scene group is the field every file in the folder ends in; one file's last field is its title's.
  {
    id: "scene-group-folder",
    library: ["Glass Hours", "Sundial"],
    files: ["01-velvet_harbor-glass_hours-grp.flac", "02-velvet_harbor-sundial-grp.flac"],
    missing: [],
  },
  {
    id: "scene-group-one-file",
    library: ["Glass Hours"],
    files: ["01-velvet_harbor-glass_hours-grp.flac"],
    missing: ["01-velvet_harbor-glass_hours-grp.flac"],
  },
  {
    id: "scene-tails-differ",
    library: ["Glass Hours", "Sundial"],
    files: ["01-velvet_harbor-glass_hours-pt2.flac", "02-velvet_harbor-sundial-grp.flac"],
    missing: ["01-velvet_harbor-glass_hours-pt2.flac", "02-velvet_harbor-sundial-grp.flac"],
  },
  // An exact match before a tolerant one, whichever file comes first.
  {
    id: "short-title-inside-long",
    library: ["Harbor Rain"],
    files: ["01 Rain.flac", "05 Harbor Rain.flac"],
    missing: ["01 Rain.flac"],
  },
  {
    id: "exact-before-loose",
    library: ["Glass Hours"],
    files: ["Track01 Glass Hours.flac", "02 Glass Hours.flac"],
    missing: ["Track01 Glass Hours.flac"],
  },
  {
    id: "nothing-owned",
    library: ["Glass Hours"],
    files: ["01 Copper Weather.flac", "02 Sundial.flac"],
    missing: ["01 Copper Weather.flac", "02 Sundial.flac"],
  },
]

const root = join(import.meta.dir, "..", "fixtures", "matching")
const note = "Generated by scripts/matching-fixtures.ts. Made-up names only."
writeFileSync(join(root, "albums.json"), JSON.stringify({ note, cases: albums }, null, 1) + "\n")
writeFileSync(join(root, "tracks.json"), JSON.stringify({ note, ...CONTEXT, cases: tracks, folders }, null, 1) + "\n")
console.log(`albums: ${albums.length}, tracks: ${tracks.length}, folders: ${folders.length}`)

// --- Oracle: many titles crossed with every decoration, judged by main's matcher too ----------
//
// Each pair is a file against one library song. `owned` is what a person means: built from the
// same title, it's the same song (1); built from another title or a version, it isn't (0); 2
// is either. `main` is
// what main's matcher said (track-name.main.ts). The tests hold every matcher to `owned`, and the
// web test also checks that whatever main owned and this doesn't is one of `reason`s reviewed
// there as main's mistakes.

const BASES = [
  "Glass Hours",
  "Northern Static",
  "Café Brindle",
  "Salt & Ember",
  "Hullo, Kestrel!",
  "Don't Fold Now",
  "Copper Weather",
  "Velvet Noon",
  "Paper Moon Waltz",
  "99 Lanterns",
  "Sundial",
  "Tide, Pt. 1",
  "Ōkami Road",
  "Zoë's Kite",
  "Little Ash",
  "Kettles & Kites",
  "ひかり",
]

/** How the title itself is written in the file. */
const WRITTEN: [string, (t: string) => string][] = [
  ["as-is", (t) => t],
  ["upper", (t) => t.toUpperCase()],
  ["lower", (t) => t.toLowerCase()],
  ["no-accents", strip],
  ["and", (t) => t.replace(/&/g, "and")],
  ["full-width", wide],
]

/** Decorations that leave the song the same, file side. */
const SAME_DECOR = [
  "",
  " (Remastered)",
  " (2011 Remaster)",
  " - 2011 Remaster",
  " - Remastered 2011",
  " - Remastered",
  " [24-96]",
  " [24bit-96kHz]",
  " (24bit)",
  " [24 Bit]",
  " (16-44.1)",
  " [24-192 FLAC]",
  " [FLAC]",
  " (MP3 320)",
  " (320kbps)",
  " [320 kbps]",
  " [HQ]",
  " (Hi-Res)",
  " [Lossless]",
  " (WEB)",
  " (2011)",
  " [2011]",
  " (Remastered) [24-96]",
  " - 2011 Remaster [24-96]",
  " - 24 Bit Remaster",
  " - 24-Bit Remaster",
  " (feat. Bo Rix)",
  " [ft. Bo Rix]",
  " feat. Bo Rix",
  " (with Bo Rix)",
  " (feat. Bo Rix) [FLAC]",
  " [Explicit]",
  " (Explicit) [24-96]",
  " (Bonus Track)",
  " (Album Version)",
  " (Mono)",
  ' (From "Paper Ships")',
  " (Original Mix)",
  " (Remastered 2011 Version)",
]

/** Library-side spellings of the same song. */
/** Tags only main's tolerant match lets through: nobody listed them, and none names another song. */
const LOOSE_DECOR = [
  " [E]",
  " (E)",
  " {Explicit}",
  " (Official Audio)",
  " (Official Video)",
  " (Mastered for iTunes)",
  " (Vinyl Rip)",
  " [SACD]",
  " [CAT-0123]",
  " (Hidden Track)",
  " (Deluxe)",
  " (Single)",
  " - Single",
  " ft Bo Rix",
  " (Remastered) [E]",
]

const LIBRARY_DECOR: [string, (t: string) => string][] = [
  ["plain", (t) => t],
  ["remastered", (t) => `${t} (Remastered)`],
  ["year", (t) => `${t} (2011)`],
  ["24-bit-remaster", (t) => `${t} - 24-Bit Remaster`],
  ["dash-remaster", (t) => `${t} - 2011 Remaster`],
  ["explicit", (t) => `${t} [Explicit]`],
  ["feat", (t) => `${t} (feat. Bo Rix)`],
  ["artist-prefix", (t) => `Velvet Harbor - ${t}`],
  ["from", (t) => `${t} (From "Paper Ships")`],
]
const LOOSE_LIBRARY_DECOR: [string, (t: string) => string][] = [
  ["e", (t) => `${t} [E]`],
  ["single", (t) => `${t} (Single)`],
  ["dash-single", (t) => `${t} - Single`],
  ["official", (t) => `${t} (Official Audio)`],
]

/** Another recording or another song, with the reason main may have owned it. */
const OTHER_DECOR: [string, string][] = [
  [" (Live)", "version"],
  [" - Live", "version"],
  [" (Remix)", "version"],
  [" (Acoustic)", "version"],
  [" (Demo)", "version"],
  [" (Instrumental)", "version"],
  [" (Radio Edit)", "version"],
  [" (Extended Mix)", "version"],
  [" (Reprise)", "version-word-main-missed"],
  [" (Interlude)", "version-word-main-missed"],
  [" Again", "longer-title"],
  [" Pt. 2", "part-number"],
  [", Part 2", "part-number"],
  [" (Part II)", "part-number"],
  // Takes, rehearsals and skits are other recordings.
  [" (Alternate Take)", "take-or-skit"],
  [" (Early Take)", "take-or-skit"],
  [" (Rehearsal)", "take-or-skit"],
  [" (Skit)", "take-or-skit"],
  [" (Outtake)", "take-or-skit"],
  // A note word beside a version word hides nothing.
  [" (Clean Harbor Remix)", "note-hides-version"],
  [" (Live - Remastered 2011)", "note-hides-version"],
  [" (Mono Remix)", "note-hides-version"],
  [" (Explicit Remix)", "note-hides-version"],
  [" (Re-Recorded)", "note-hides-version"],
  [" (Intro)", "note-hides-version"],
  [" (8D Audio)", "note-hides-version"],
  [" II", "note-hides-version"],
]

/** Every way a shared file is named around its title. `dashes`: the form breaks a "-" in the title. */
const FORMS: [string, (t: string) => string, { dashes?: boolean; loose?: boolean }?][] = [
  ["plain", (t) => t],
  ["numbered", (t) => `01 - ${t}`],
  ["dotted", (t) => `01. ${t}`],
  ["spaced", (t) => `01 ${t}`],
  ["disc", (t) => `1-01 ${t}`],
  ["vinyl", (t) => `A1 ${t}`],
  ["paren-number", (t) => `(01) ${t}`],
  ["square-number", (t) => `[01] ${t}`],
  ["en-dash-tight", (t) => `01–${t}`],
  ["en-dash", (t) => `01 – ${t}`],
  ["em-dash", (t) => `01 — ${t}`],
  ["underscores", (t) => `01_${t.replace(/ /g, "_")}`],
  ["number-artist", (t) => `01 - Velvet Harbor - ${t}`],
  ["number-artist-underscore", (t) => `01 Velvet Harbor_${t}`],
  ["artist-number", (t) => `Velvet Harbor - 01 - ${t}`],
  ["number-guest", (t) => `01 - Other Guy - ${t}`],
  ["title-artist", (t) => `01 ${t} - Velvet Harbor`],
  ["full-name", (t) => `Velvet Harbor - Glass Hours - 01 - ${t}`],
  ["artist-title", (t) => `Velvet Harbor - ${t}`],
  ["scene", (t) => `01-velvet_harbor-${t.toLowerCase().replace(/ /g, "_")}`, { dashes: true }],
  // Shapes only main's tolerant match reads: the title is somewhere in the name.
  ["track-word", (t) => `Track01 ${t}`, { loose: true }],
  ["disc-letter", (t) => `D1-01 ${t}`, { loose: true }],
  ["catalogue", (t) => `[ABC-123] 01 ${t}`, { loose: true }],
  ["artist-after", (t) => `01 - ${t} (Velvet Harbor)`, { loose: true }],
]
const EXTENSIONS = ["flac", "mp3", "MP3", "m4a", "opus", "FLAC"]

/** Titles that hold another title: main's substring rule owned these. */
/** A short title inside a longer one, in a word or as whole words: never the same song. */
const OTHER_TITLES: [string, string][] = [
  ["Night", "Nightmare"],
  ["Glow", "Glowing"],
  ["Flares", "Northern Flares"],
  ["Home", "Homeward"],
  ["Copper", "Copper Weather"],
  ["Tide, Pt. 1", "Tide, Pt. 2"],
  ["Rain", "Harbor Rain"],
  ["Kestrel", "Kestrel Song"],
  ["Lanterns", "Paper Lanterns"],
  ["Glass Hours", "Glass Hours II"],
  ["Salt & Ember", "Salt & Ember Waltz"],
  ["Little Ash", "Little Ash Falling"],
]

type Pair = [file: string, library: string, owned: 0 | 1, main: 0 | 1, reason: string]
const pairs: Pair[] = []
const seen = new Set<string>()
const mainOwns = (file: string, library: string) =>
  main.sameTitle(main.titleKey(main.parseTrackName(file).title), main.titleKey(library))
let n = 0
type Form = (typeof FORMS)[number]
function pair(forms: Form[], form: number, title: string, library: string, owned: boolean, reason: string) {
  const [, shape, rules] = forms[form % forms.length]
  const file = `${shape(title)}.${EXTENSIONS[n++ % EXTENSIONS.length]}`
  if (seen.has(file + "\u0000" + library)) return
  seen.add(file + "\u0000" + library)
  const main = mainOwns(file, library)
  pairs.push([file, library, owned ? 1 : 0, main ? 1 : 0, reason])
}

/** main's tolerance needs four letters of a Latin title: "ひかり [E]" isn't for it. */
const latin = (title: string) => /^[\p{Script=Latin}\p{N}\p{P}\p{Zs}&]+$/u.test(title)
const EXACT_FORMS = FORMS.filter(([, , rules]) => !rules?.loose)

let k = 0
for (const base of BASES) {
  const forms = latin(base) ? FORMS : EXACT_FORMS
  const decors = latin(base) ? [...SAME_DECOR, ...LOOSE_DECOR] : SAME_DECOR
  const libraries = latin(base) ? [...LIBRARY_DECOR, ...LOOSE_LIBRARY_DECOR] : LIBRARY_DECOR
  // Every decoration on both sides, the file named one way or another.
  for (const decor of decors) {
    for (const [, library] of libraries) {
      const [, write] = WRITTEN[k % WRITTEN.length]
      pair(forms, k++, write(base) + decor, library(base), true, "")
    }
  }
  // Every file shape, with a few decorations.
  for (let form = 0; form < forms.length; form++) {
    const few = ["", " (Remastered) [24-96]", " - 2011 Remaster", " [FLAC]", " (feat. Bo Rix)", " (2011)"]
    if (latin(base)) few.push(" [E]", " (Official Video)")
    for (const decor of few) {
      for (const [, library] of libraries.slice(0, 4)) pair(forms, form, base + decor, library(base), true, "")
    }
    for (const [decor, reason] of OTHER_DECOR) {
      const [, library] = libraries[k++ % libraries.length]
      pair(forms, form, base + decor, library(base), false, reason)
    }
  }
}
for (const [short, long] of OTHER_TITLES) {
  for (let form = 0; form < FORMS.length; form++) {
    for (const decor of ["", " (Remastered)", " [FLAC]", " (feat. Bo Rix)", " [E]"]) {
      pair(FORMS, form, long + decor, short, false, "longer-title")
      pair(FORMS, form, short + decor, long, false, "shorter-title")
    }
  }
}
// Another recording is never owned through a tag (the fifth judge's probes): "Lanterns [E]"
// isn't "Lanterns (MTV Unplugged)", "Lanterns (Live)" isn't "Live (Official Audio)".
const RECORDINGS = [
  " (MTV Unplugged)",
  " (Unplugged)",
  " (Sped Up)",
  " (Slowed)",
  " (Slowed + Reverb)",
  " (Session)",
  " (Orchestral)",
  " (Live)",
  " [Live at the Hall]",
  " (Acoustic)",
  " [Remix]",
  " (Piano Version)",
  " (Stripped)",
  " (Karaoke)",
  " - Live",
  " - Sped Up",
]
const TAGS = ["", " [E]", " (E)", " (Official Audio)", " {Explicit}", " [FLAC]", " (Deluxe)"]
let r = 0
for (const base of BASES.filter(latin)) {
  for (const recording of RECORDINGS) {
    for (const tag of TAGS) {
      pair(FORMS, r++, base + tag, base + recording, false, "other-recording")
      pair(FORMS, r++, base + recording, base + tag, false, "other-recording")
      // The version word as a title of its own. Not after a dash: "Glass Hours - Live" can be
      // the song "Live" by an artist named Glass Hours.
      if (recording.startsWith(" - ")) continue
      const word = recording.replace(/^[\s(\[]+|[)\]]$/g, "")
      pair(FORMS, r++, base + recording, word + tag, false, "recording-word-title")
      pair(FORMS, r++, word + tag, base + recording, false, "recording-word-title")
    }
  }
}
// Other songs, with tags either side.
for (const a of BASES) {
  for (const b of BASES) {
    if (a === b) continue
    for (const tag of TAGS) pair(FORMS.filter(([, , rules]) => latin(a) || !rules?.loose), r++, a + tag, b, false, "other-song")
  }
}

// A tail after a dash, an underscore or a scene field is the title's own: "07 Glass Hours - Part 2",
// "06 Glass Hours_ Part 2", "01-velvet_harbor-glass_hours-pt2" and "01 Love - Song" are other songs.
const TAILS = ["Part 2", "Pt. 2", "Intro", "Outro", "Again", "II", "2", "8D", "Skit", "Song", "Waltz"]
for (const base of BASES.filter(latin)) {
  for (const tail of TAILS) {
    const scene = (t: string) => t.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "_").replace(/^_|_$/g, "")
    for (const file of [
      `07 ${base} - ${tail}`,
      `07 - ${base} - ${tail}`,
      `06 ${base}_ ${tail}`,
      `01-velvet_harbor-${scene(base)}-${scene(tail)}`,
    ]) {
      const name = `${file}.${EXTENSIONS[n++ % EXTENSIONS.length]}`
      if (seen.has(name + "\u0000" + base)) continue
      seen.add(name + "\u0000" + base)
      pairs.push([name, base, 0, mainOwns(name, base) ? 1 : 0, "title-tail"])
    }
  }
}
// A bracket word nobody listed is another recording: only known tags drop out (the eighth
// review). Its own list, then made-up words, both ways, beside a tag or not.
const UNKNOWN = [
  "Reimagined", "Redux", "Medley", "Freestyle", "Commentary", "Interview", "Track by Track",
  "Chopped and Screwed", "En Español", "In Concert", "Unreleased", "Duet", "Snippet",
  "Monologue", "Stereophonic", "Mono Single Version", "Bonus Version", "Single Version",
]
let seed = 7
const random = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648
const SYLLABLES = ["bra", "ven", "tol", "mir", "ka", "zu", "lo", "dre", "fen", "quo", "ris", "sa", "mo", "tek", "ul", "pha"]
const madeUp = () => {
  const word = Array.from({ length: 2 + Math.floor(random() * 2) }, () => SYLLABLES[Math.floor(random() * SYLLABLES.length)]).join("")
  return word[0].toUpperCase() + word.slice(1)
}
let u = 0
for (const base of BASES) {
  const words = [...UNKNOWN, ...Array.from({ length: 12 }, madeUp)]
  for (const word of words) {
    for (const bracket of [`(${word})`, `[${word}]`]) {
      const tag = TAGS[u % TAGS.length]
      pair(FORMS.filter(([, , rules]) => latin(base) || !rules?.loose), u++, `${base} ${bracket}${tag}`, base, false, "unknown-bracket")
      pair(FORMS.filter(([, , rules]) => latin(base) || !rules?.loose), u++, base + tag, `${base} ${bracket}`, false, "unknown-bracket")
    }
  }
}

// The ninth review: a version beside a year, a credit with an ensemble, and "Original Version"
// are other recordings; more tags (official music video, LP version, remasters in other
// languages, catalogue numbers) still drop out. Both ways, in every file shape.
const VERSION_TAGS = [
  " (Live 1977)", " (Live, 2011)", " (Remix 2011)", " (Demo 1975)", " (Edit 2019)", " (Take 12)", " [Dub 2000]",
  " (Live [2011])", " (with Orchestra)", " (with the Harbor Symphony)", " (with Strings)", " (feat. the Choir)",
  " (Original Version)", " - From Live at the Hall", " (From Live at the Hall)", " [LIVE-1977]",
]
const MORE_TAGS = [
  " (Official Music Video)", " (Official 4K Video)", " (Official HD Video)", " (Official Lyric Video)",
  " (LP Version)", " (Remastered Edition)", " (Remastered In 2011)", " (Dirty)", " (Remasterizado)",
  " (Remasterizada)", " (Remasterisé)", " (Remastert)", " (Rimasterizzato)", " [ABC-1234]", " [SRCS1234]",
]
// The tenth review: a credit naming a group, a source that
// isn't a release, and work or version numbers are other recordings; more tags drop out.
const GROUP = [
  "trio", "quartet", "quintet", "sextet", "septet", "octet", "combo", "orchestra", "orchestre", "orquesta", "orkest",
  "orch.", "philharmonic", "philharmonia", "sinfonia", "symphony", "choir", "chorus", "singers", "band", "ensemble",
  "horns", "brass", "strings",
]
const cap = (w: string) => w[0].toUpperCase() + w.slice(1)
const SIGNIFICANT = ["V2", "Ver2", "Rev2", "Mk2", "No2", "Act2", "Pt2", "Part2", "Op27", "Vol2"]
const VERSION_LETTERS = [
  "rmx", "mix", "edit", "demo", "remix", "live", "take", "dub", "ver", "rev", "vip", "pt", "part", "intro", "outro",
  "skit", "alt", "sped", "cover", "piano", "reprise", "session",
]
VERSION_TAGS.push(
  " (Single Version)", " (feat. Orquesta Rix)", " ft. Bo Rix Trio",
  ...GROUP.flatMap((g) => [` (feat. Bo Rix ${cap(g)})`, ` (with the Rix ${cap(g)})`, ` [ft. Harbor ${cap(g)}]`]),
  " (From the Concert)", " (From the Tour)", " (From the Hall)", " (From the Session)", " - From the Concert",
  ...Array.from({ length: 6 }, () => [` (From Live at the ${madeUp()} Hall)`, ` - From the ${madeUp()} Tour`, ` (From ${madeUp()})`]).flat(),
  " (BWV 1007)", " [BWV-1007]", " (Op. 27)", " [KV-331]", " [HOB-16]", " [HWV-56]", " [RV-269]", " [WOO-59]", " (D. 960)",
  ...VERSION_LETTERS.flatMap((w) => [` [${w.toUpperCase()}-1234]`, ` [${w.toUpperCase()}1234]`, ` ${cap(w)}2`]),
  ...SIGNIFICANT.flatMap((t) => [` ${t}`, ` (${t})`]),
)
MORE_TAGS.push(
  " - Remastered Edition", " - Official Music Video", " - Remasterizado", " 2011 Remaster", " 2011 Remastered",
  " (Produced by Bo Rix)", " (with Velvet Harbor)", " (From the Film Paper Ships)", " (From the Motion Picture Soundtrack)",
  " (From the Series Night Market)", " (From the Musical Paper Ships)", " (From the Game Paper Ships)",
  " (From the Album Paper Ships)", " - From the Film Paper Ships", " (Prod. by Bo Rix)",
  // The eleventh review: "with" is a credit like "feat."; more tags.
  " (with Bo Rix)", " (with Mira Okonkwo)", " (with Bo Rix & Mira Okonkwo)", " (with Bo Rix, Mira Okonkwo)",
  " [with Bo Rix]", " (With Lyrics)", " (Music Video)", " (From 'Paper Ships')", " (From \u2018Paper Ships\u2019)",
  " (Expanded Edition)",
)
let v = 0
for (const base of BASES.filter(latin)) {
  for (const tag of VERSION_TAGS) {
    pair(FORMS, v++, base + tag, base, false, "version-tag")
    pair(FORMS, v++, base, base + tag, false, "version-tag")
  }
  for (const tag of MORE_TAGS) {
    pair(FORMS, v++, base + tag, base, true, "")
    pair(FORMS, v++, base, base + tag, true, "")
  }
}

// A duet credited "with" on one side and "feat." on the other, and "Pt." beside "Part".
for (const base of BASES.filter(latin)) {
  for (let form = 0; form < FORMS.length; form++) {
    pair(FORMS, form, `${base} (with Bo Rix)`, `${base} (feat. Bo Rix)`, true, "")
    pair(FORMS, form, `${base} (feat. Bo Rix)`, `${base} (with Bo Rix)`, true, "")
    pair(FORMS, form, `${base}, Pt. 2`, `${base}, Part 2`, true, "")
    pair(FORMS, form, `${base}, Part 2`, `${base}, Pt. 2`, true, "")
  }
}

// What may follow the title after a dash: the artist, a featured artist, tags.
for (const tail of ["Velvet Harbor", "feat. Bo Rix", "ft Bo Rix", "Official Audio", "2011 Remaster", "FLAC"]) {
  const name = `07 Sundial - ${tail}.flac`
  pairs.push([name, "Sundial", 1, mainOwns(name, "Sundial") ? 1 : 0, ""])
}

// The fourth judge's probes, every one against every shape.
for (const probe of LOOSE_DECOR) {
  for (let form = 0; form < FORMS.length; form++) pair(FORMS, form, `Glass Hours${probe}`, "Glass Hours", true, "")
}
writeFileSync(
  join(root, "oracle.json"),
  JSON.stringify({ note, ...CONTEXT, pairs }).replace(/\],\[/g, "],\n[") + "\n",
)
console.log(`oracle: ${pairs.length} pairs, ${pairs.filter((p) => p[3] && !p[2]).length} main got wrong`)
