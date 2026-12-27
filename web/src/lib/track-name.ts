/**
 * Every match reads the same titles and file names over and over (each file against each song),
 * so the pure readings below are remembered by their text.
 */
const CACHES = {
  titleKey: new Map<string, string>(),
  libraryTitleKey: new Map<string, string>(),
  looseWords: new Map<string, string[]>(),
  recordingMarks: new Map<string, string>(),
  bareTitle: new Map<string, string>(),
  looseForms: new Map<string, string[]>(),
  fileReadings: new Map<string, { titles: string[]; loose: string[] }>(),
  drops: new Map<string, boolean>(),
  isDashLabel: new Map<string, boolean>(),
  isQuality: new Map<string, boolean>(),
  tailDrops: new Map<string, boolean>(),
  fileForms: new Map<string, FileForms>(),
}
function remember<R>(cache: Map<string, R>, key: string, make: () => R): R {
  const hit = cache.get(key)
  if (hit !== undefined) return hit
  const made = make()
  // Bounded: a long search reads many names, and a cleared cache only costs a re-read.
  if (cache.size >= (cache === CACHES.fileForms ? 2_000 : 8_000)) cache.clear()
  cache.set(key, made)
  return made
}
/** How many readings are remembered, across every cache (for the memory test). */
export const remembered = () => Object.values(CACHES).reduce((n, c) => n + c.size, 0)
const contextKey = (artists: readonly (string | null | undefined)[]) => artists.map((a) => a ?? "").join("\u0001")

const AUDIO = new Set(["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "opus", "ogg", "oga", "wv", "ape", "dsf", "dff"])

export type TrackName = {
  /** Printed position: "3", "2-04", or a vinyl side like "A1". */
  position?: string
  title: string
  extension: string
}

/**
 * Pull a track position and a readable title out of a shared file name.
 *
 *   "Pink Floyd - The Dark Side of the Moon - 03 - Time.flac" → { position: "3", title: "Time" }
 *   "01. Speak to Me.flac"                                   → { position: "1", title: "Speak to Me" }
 *   "2-04 Lift.flac"                                         → { position: "2-4", title: "Lift" }
 *   "A1. Sixtyniner.flac"                                    → { position: "A1", title: "Sixtyniner" }
 *
 * `context` names the album and its artist, when known: "03 - Pink Floyd - Time.flac" is then
 * "Time" too.
 *
 * Non-audio files keep their full name: "cover.jpg" stays "cover.jpg".
 */
export function parseTrackName(fileName: string, context: readonly (string | null | undefined)[] = []): TrackName {
  const dot = fileName.lastIndexOf(".")
  const extension = dot > 0 ? fileName.slice(dot + 1).toLowerCase() : ""
  if (!AUDIO.has(extension)) return { title: fileName, extension }

  const raw = tidyStem(fileName.slice(0, dot))
  // Scene releases: "01-radiohead-creep_(original_version).flac".
  const scene = !raw.includes(" ") ? raw.match(/^(\d{1,3})-([^-].*)$/) : null
  if (scene) {
    const parts = sceneParts(raw) ?? []
    const title = parts.length > 1 ? parts.slice(1).join(" - ") : parts[0]
    if (title) return { position: String(Number(scene[1])), title: tidyCase(title), extension }
  }

  const stem = raw.replace(/_/g, " ").trim()

  // "Artist - Album - 03 - Title": the segment that is just a number.
  const parts = stem.split(/\s+-\s+/)
  const numberIndex = parts.findIndex((p) => /^\d{1,3}$/.test(p.trim()))
  if (numberIndex >= 0 && numberIndex < parts.length - 1) {
    // "03 - Artist - Title": the artist or album the context names isn't the title, unless all
    // that follows it is a label ("03 - Artist - 2011 Remaster" is a song named after them).
    const known = new Set(context.map((c) => titleKey(c ?? "")).filter(Boolean))
    let rest = parts.slice(numberIndex + 1)
    while (rest.length > 1 && known.has(titleKey(rest[0])) && !isDashLabel(rest[1])) rest = rest.slice(1)
    return { position: String(Number(parts[numberIndex])), title: rest.join(" - "), extension }
  }

  const vinyl = stem.match(/^([A-H]\d{1,2})[\s.\-)]+(.+)$/)
  if (vinyl) return { position: vinyl[1], title: vinyl[2], extension }

  const numbered = stem.match(/^(?:(\d)[-.])?(\d{1,3})[\s.\-)]+(.+)$/)
  if (numbered) {
    const position = numbered[1] ? `${numbered[1]}-${Number(numbered[2])}` : String(Number(numbered[2]))
    return { position, title: numbered[3].replace(/^[-.\s]+/, ""), extension }
  }

  // "Artist - Title", but not "Title - 2011 Remaster": a label after the dash isn't the title.
  while (parts.length > 1 && isDashLabel(parts.at(-1) ?? "")) parts.pop()
  return { title: parts.at(-1) ?? stem, extension }
}

/**
 * En and em dashes read as " - ", an underscore beside spaces too, and a bracketed number as a plain one: "(01) Title" and
 * "01 – Title" are "01 Title" and "01 - Title".
 */
function tidyStem(stem: string): string {
  const trimmed = stem.trim()
  // Beside spaces, an underscore is a separator: "01 Velvet Harbor_Glass Hours".
  const spaced = trimmed.includes(" ") ? trimmed.replace(/\s*_\s*/g, " - ") : trimmed
  return spaced
    .replace(/\s+[–—]\s+/g, " - ")
    // "01–Glass Hours": a dash straight after the number.
    .replace(/^(\d{1,3})\s*[–—]\s*/, "$1 - ")
    .replace(/^(?:\((\d{1,3})\)|\[(\d{1,3})\])\s*/, (_, round?: string, square?: string) => `${round ?? square} `)
}

/** A dash tail that names a version: "- Live", "- Radio Edit". Another recording, not an artist. */
const VERSION_TAIL =
  /\b(live|remix|mix|edit|acoustic|instrumental|demo|reprise|version|session|unplugged|rework|dub|extended|karaoke|cappella|acapella|stripped|cover|sped|slowed|reverb|orchestral|piano|nightcore|sessions|interlude|vip|pt|part|intro|outro|again|8d|takes?|outtake|alternate|alt|rehearsal|skit)\b|^\s*(ii|iii|iv|vi|vii|viii|ix|xi|xii)\s*$/i

/**
 * Every title a shared file name could hold, best guess first. After a track number, any one
 * dash segment, first or last, may be an artist: "01 - Other Guy - Title" on a compilation,
 * "01 Title - Velvet Harbor". A segment that names a version ("- Live") never is, and the
 * album or its artist (`context`) is never the title.
 * The whole name is a guess too, for titles that start with a number ("99 Lanterns").
 */
export function fileTitles(fileName: string, context: readonly (string | null | undefined)[] = []): string[] {
  const primary = parseTrackName(fileName, context)
  const dot = fileName.lastIndexOf(".")
  if (!AUDIO.has(primary.extension)) return [primary.title]
  const stem = tidyStem(fileName.slice(0, dot)).replace(/_/g, " ").trim()
  const titles = [primary.title, stem]
  const parts = stem.split(/\s+-\s+/)
  const numberIndex = parts.findIndex((p) => /^\d{1,3}$/.test(p.trim()))
  let rest: string[] | null = null
  if (numberIndex >= 0 && numberIndex < parts.length - 1) rest = parts.slice(numberIndex + 1)
  else {
    const after = stem.match(/^(?:[A-H]\d{1,2}|(?:\d[-.])?\d{1,3})[\s.\-)]+(.+)$/)
    if (after) rest = after[1].replace(/^[-.\s]+/, "").split(/\s+-\s+/)
  }
  if (rest) {
    titles.push(rest.join(" - "))
    if (rest.length > 1) {
      titles.push(rest.slice(1).join(" - "))
      // The last segment goes only when it's the artist the context knows ("03 Glass Hours -
      // Velvet Harbor"), a featured artist or tags: "07 Glass Hours - Part 2" and "01 Love - Song"
      // keep it. "03 - Glass Hours - Official Audio" isn't the album "Glass Hours".
      const before = rest.slice(0, -1).join(" - ")
      const known = (part: string) => context.some((c) => !!c && titleKey(c) === titleKey(part))
      const tail = rest.at(-1) ?? ""
      if (known(tail) || (tailDrops(tail) && !known(before))) titles.push(before)
    }
  }
  // A scene title's own tail goes the same way: "ひかり - 24-bit remaster".
  const own = dashParts(titles[0])
  if (own.length > 1 && tailDrops(own.at(-1) ?? "")) {
    const before = own.slice(0, -1).join(" - ")
    if (!context.some((c) => !!c && titleKey(c) === titleKey(before))) titles.push(before)
  }
  return [...new Set(titles.filter(Boolean))]
}

/**
 * The group every scene-named file in a folder ends in: "grp" for "01-velvet_harbor-glass_hours-grp"
 * beside "02-velvet_harbor-sundial-grp". Only when two or more files are scene-named and all end in
 * the same field, which names no version: one file's last field is its title's.
 */
export function sceneGroup(files: readonly string[]): string | null {
  let group: string | null = null
  let count = 0
  for (const file of files) {
    const dot = file.lastIndexOf(".")
    if (dot <= 0 || !AUDIO.has(file.slice(dot + 1).toLowerCase())) continue
    const parts = sceneParts(tidyStem(file.slice(0, dot)))
    if (!parts) continue
    if (parts.length < 3) return null
    const last = (parts.at(-1) ?? "").toLowerCase()
    if (group !== null && group !== last) return null
    group = last
    count++
  }
  return group !== null && count >= 2 && !VERSION_TAIL.test(group) ? group : null
}

/** A file's name without its folder's scene group: "01-velvet_harbor-glass_hours.flac". */
export function withoutGroup(fileName: string, group: string): string {
  const dot = fileName.lastIndexOf(".")
  const dash = dot < 0 ? -1 : fileName.slice(0, dot).lastIndexOf("-")
  if (dash < 0) return fileName
  const field = fileName.slice(dash + 1, dot).replace(/_/g, " ").trim().toLowerCase()
  const parts = sceneParts(tidyStem(fileName.slice(0, dot)))
  return field === group && !!parts && parts.length >= 3 ? fileName.slice(0, dash) + fileName.slice(dot) : fileName
}

/** A scene release's name after its number: "01-velvet_harbor-glass_hours-grp" is "velvet harbor", "glass hours", "grp". */
function sceneParts(raw: string): string[] | null {
  const scene = !raw.includes(" ") ? raw.match(/^(\d{1,3})-([^-].*)$/) : null
  if (!scene) return null
  // A spaced dash is the title's own: "ひかり_-_24-bit_remaster" is "ひかり - 24-bit remaster".
  const cut = scene[2].indexOf("_-_")
  const fields = cut < 0 ? scene[2] : scene[2].slice(0, cut)
  const tail = cut < 0 ? "" : scene[2].slice(cut + 3).replace(/_/g, " ").trim()
  const parts = fields.split("-").map((p) => p.replace(/_/g, " ").trim()).filter(Boolean)
  if (tail && parts.length > 0) parts[parts.length - 1] += ` - ${tail}`
  return parts
}

/** Scene file names are all lower case; "creep (original version)" reads as "Creep (Original Version)". */
function tidyCase(title: string): string {
  if (title !== title.toLowerCase()) return title
  return title.replace(/(^|[\s([])(\p{L})/gu, (_, before: string, letter: string) => before + letter.toUpperCase())
}

/** A scene release folder: "Hum-Youd_Prefer_An_Astronaut-1995-FLAC". Its name is for machines. */
export function isSceneName(folder: string): boolean {
  return !folder.includes(" ") && folder.includes("-") && (folder.includes("_") || folder.split("-").length > 3)
}

/** Words that name another recording or song, even beside a note word: "(Mono Remix)". */
const VERSION_WORDS = new Set([
  ...["remix", "mix", "edit", "live", "acoustic", "instrumental", "demo", "rework", "vip", "dub", "extended"],
  ...["again", "pt", "part", "reprise", "interlude", "intro", "outro", "session", "sessions", "unplugged", "sped"],
  ...["slowed", "orchestral", "karaoke", "cappella", "acapella", "stripped", "cover", "piano", "reverb", "nightcore"],
  ...["recorded", "rerecorded", "8d", "take", "takes", "outtake", "alternate", "alt", "rehearsal", "skit"],
])
const namesVersion = (text: string) => text.toLowerCase().split(/[^\p{L}\p{N}]+/u).some((w) => VERSION_WORDS.has(w))

/** Words that name a group, so a credit with one is another recording: "(feat. the Kestrel Trio)". */
const GROUP = new Set([
  ...["trio", "quartet", "quintet", "sextet", "septet", "octet", "combo", "orchestra", "orchestre", "orquesta"],
  ...["orkest", "orch", "philharmonic", "philharmonia", "sinfonia", "symphony", "symphonic", "choir", "chorus"],
  ...["singers", "band", "ensemble", "horns", "brass", "strings", "live", "unplugged", "session"],
])

/** A credit that names no version and no group: "feat. Bo Rix". */
const plainCredit = (text: string) =>
  !namesVersion(text) && !text.toLowerCase().split(/[^\p{L}\p{N}]+/u).some((w) => GROUP.has(w))

/** What a "From …" may name and still be the same recording: a release, or a quoted title. */
const SOURCE_KINDS = new Set(["film", "movie", "motion", "picture", "soundtrack", "ost", "series", "show", "game", "musical", "album", "ep"])

/** "From \"Paper Ships\"", "From the Motion Picture Soundtrack". "From the Concert" is another recording. */
const sourceNote = (text: string) =>
  (/["\u201c\u201d«»\u2018\u2019]/.test(text) || (text.match(/'/g) ?? []).length >= 2 || text.toLowerCase().split(/[^\p{L}\p{N}]+/u).some((w) => SOURCE_KINDS.has(w))) &&
  plainCredit(text)

/** Letters that make a catalogue-like token a version ("RMX-1234") or a work number ("BWV1007"). */
const NOT_CATALOGUE = ["rmx", "mix", "edit", "demo", "remix", "live", "take", "dub", "version", "ver", "rev", "v"]
const WORK_NUMBERS = new Set(["bwv", "op", "k", "kv", "hob", "d", "rv", "hwv", "s", "woo"])

/** A catalogue number: one token of letters that name no version, then digits ("ABC-1234", "SRCS1234"). */
function isCatalogue(text: string): boolean {
  const m = text.trim().toLowerCase().match(/^([a-z]{2,6})[-_]*(\d{2,6})$/)
  return !!m && !VERSION_WORDS.has(m[1]) && !NOT_CATALOGUE.some((v) => m[1].includes(v)) && !WORK_NUMBERS.has(m[1])
}

/** Words that only tag a recording, on their own. */
const TAG_WORDS = new Set([
  ...["e", "explicit", "clean", "dirty", "uncensored", "mastered", "digital", "digitally", "mono", "stereo"],
  ...["official", "audio", "video", "lyric", "lyrics", "visualizer", "visualiser", "bonus", "hidden", "album"],
  ...["vinyl", "sacd", "deluxe", "single", "hq", "hd"],
])
/**
 * Words that tag a recording only after one of these: "Album Version", "Bonus Track", "Official
 * Music Video", "Remastered In 2011". "(Bonus Version)" and "(Original Version)" are versions.
 */
const TAG_AFTER: Record<string, string[]> = {
  version: ["album", "explicit", "clean", "remastered"],
  track: ["bonus", "hidden"],
  rip: ["vinyl"],
  for: ["mastered"],
  itunes: ["for"],
  edition: ["deluxe", "remastered"],
  in: ["remastered"],
  music: ["official"],
  "4k": ["official"],
}
/** Two words that tag a recording only together. */
const TAG_PAIRS = new Set(["original mix", "lp version", "music video", "expanded edition"])
/** A remaster in any language: "Remasterizado", "Remasterisé", "Rimasterizzato". */
const isRemaster = (w: string) => w.startsWith("remast") || w.startsWith("rimast")

/**
 * Whether every word only tags a recording: tag words, and the rest a quality tag or a year
 * ("2011 Remaster"). "(Bonus Version)" and "(Mono Single Version)" don't.
 */
function onlyTags(words: string[]): boolean {
  if (words.length === 0) return false
  const rest: string[] = []
  let prev: string | null = null
  for (let i = 0; i < words.length; i++) {
    const w = words[i]
    if (i + 1 < words.length && TAG_PAIRS.has(`${w} ${words[i + 1]}`)) {
      prev = words[++i]
      continue
    }
    const after = Object.hasOwn(TAG_AFTER, w) && prev !== null && TAG_AFTER[w].includes(prev)
    if (isRemaster(w)) prev = "remastered"
    else if (TAG_WORDS.has(w) || after) prev = w
    else rest.push(w)
  }
  return rest.length === 0 || isQuality(rest.join(" "))
}

/**
 * Whether a bracket is only a note on the recording, by an allowlist: who's on it ("feat. Bo
 * Rix", "Produced by Bo Rix") unless that names a version or a group, or the release it's from; how the file was made; a
 * catalogue number; or only tag words ("2011 Remaster", "Official Audio", "Original Mix"). Any
 * other word is another recording: "(Reimagined)", "(Monologue)". The server's `is_note`.
 */
function drops(inner: string): boolean {
  return remember(CACHES.drops, inner, () => dropsNow(inner))
}
function dropsNow(inner: string): boolean {
  const lowered = inner.toLowerCase()
  if (isQuality(lowered) || isCatalogue(lowered)) return true
  // "With" is a credit like "feat.": "(with Bo Rix)" drops, "(with the Bo Rix Trio)" doesn't.
  if (/^\s*(feat|featuring|ft|with|prod|produced)(?![a-z0-9_])/.test(lowered)) return plainCredit(lowered)
  if (/^\s*(from|taken from)(?![a-z0-9_])/.test(lowered)) return sourceNote(lowered)
  return onlyTags(lowered.split(/[^\p{L}\p{N}]+/u).filter(Boolean))
}

/** A dash tail that only labels the recording: "- 2011 Remaster", "- 24 Bit Remaster", "- Mono". */
const DASH_LABEL =
  /^\s*((\d{4}\s+)?(\d{2}[\s-]?bit\s+)?(digital(ly)?\s+)?(remaster(ed)?|explicit|clean|mono|stereo|single|bonus track|album version)(\s+(version|\d{4}))?)\s*$/i

/** A dash tail that's only labels: "2011 Remaster [24-96]", "[FLAC]", "24 Bit Remaster". */
function isDashLabel(part: string): boolean {
  return remember(CACHES.isDashLabel, part, () => isDashLabelNow(part))
}
function isDashLabelNow(part: string): boolean {
  const bare = part.replace(/\(([^)]*)\)|\[([^\]]*)\]/g, (group: string, round?: string, square?: string) => {
    const inner = round ?? square ?? ""
    return drops(inner) ? " " : group
  })
  if (!bare.trim()) return bare !== part
  if (isQuality(bare)) return true
  // Where it's from, but not "From the Concert".
  if (/^\s*(taken\s+)?from\s+\S/i.test(bare)) return sourceNote(bare)
  // The same tags as in brackets: "- Remastered Edition", "- Official Music Video".
  if (isCatalogue(bare) || onlyTags(wordsOf(bare.toLowerCase()))) return true
  return DASH_LABEL.test(bare)
}

const FORMATS = new Set(["flac", "mp3", "alac", "aac", "wav", "ogg", "opus", "m4a", "aiff", "dsd", "mqa"])
const QUALITY_WORDS = new Set(["hq", "hires", "lossless", "web", "cd", "vinyl", "v0"])
const isNumber = (w: string | undefined) => !!w && /^\d{2,3}(\.\d)?$/.test(w)

/**
 * A tag that only says how the file was made: "24-96", "24bit-96kHz", "FLAC", "320kbps",
 * "HQ", "Hi-Res", a year. The server and iOS read it word by word the same way.
 */
export function isQuality(text: string): boolean {
  return remember(CACHES.isQuality, text, () => isQualityNow(text))
}
function isQualityNow(text: string): boolean {
  const words: string[] = []
  for (const word of text.toLowerCase().replace(/hi[\s-]?res/g, "hires").split(/[\s\-/_,]+/)) {
    if (!word) continue
    if (FORMATS.has(word) || QUALITY_WORDS.has(word)) words.push(word)
    else words.push(...(word.match(/\d+(?:\.\d+)?|\p{L}+/gu) ?? [word]))
  }
  if (words.length === 0) return false
  let i = 0
  let afterFormat = false
  while (i < words.length) {
    const [a, b, c] = [words[i], words[i + 1], words[i + 2]]
    const format = FORMATS.has(a)
    if (/^\d{4}$/.test(a) || QUALITY_WORDS.has(a) || format) i += 1
    else if (isNumber(a) && (b === "kbps" || b === "khz")) i += 2
    else if (isNumber(a) && b === "bit") i += isNumber(c) ? (words[i + 3] === "khz" ? 4 : 3) : 2
    else if (isNumber(a) && isNumber(b)) i += c === "khz" ? 3 : 2
    // "MP3 320".
    else if (isNumber(a) && afterFormat) i += 1
    else return false
    afterFormat = format
  }
  return true
}

/**
 * A comparison key for song titles: case, accents, full-width letters, punctuation and notes
 * ("(Remastered)", "[feat. X]", "- 2011 Remaster", "feat. X") don't count, and "&" reads as
 * "and". Brackets that name a version, like "(Dapa remix)", stay: that's a different song.
 * Letters of any script count, so "ひかり" has a key.
 */
export function titleKey(title: string): string {
  return remember(CACHES.titleKey, title, () => titleKeyNow(title))
}
function titleKeyNow(title: string): string {
  return title
    .normalize("NFKD")
    .toLowerCase()
    .replace(LATIN_MARKS, "$1")
    // A final sigma is a sigma: "ΑΝΕΜΟΣ" is "ανεμος".
    .replace(/ς/g, "σ")
    // Marks of other scripts stay with their letter: "が" isn't "か".
    .normalize("NFC")
    .replace(/\(([^)]*)\)|\[([^\]]*)\]/g, (_, round: string | undefined, square: string | undefined) => {
      const inner = round ?? square ?? ""
      return drops(inner) ? "" : ` ${inner} `
    })
    .split(/\s+[-–—]\s+/)
    .filter((part, i) => i === 0 || !isDashLabel(part))
    .join(" ")
    // A trailing "2011 Remaster" without a dash or brackets.
    .replace(/^(.*\S)\s+\d{4}\s+remaster(ed)?\s*$/, "$1")
    .replace(/\s(feat\.?|ft\.|featuring)\s.*$/, (credit) => (plainCredit(credit) ? "" : credit))
    .replace(/&/g, "and")
    .replace(/colour/g, "color")
    .split(/[^\p{L}\p{N}]+/u)
    .map(partWord)
    .join("")
}

/**
 * The key of a library song's title. A tag-less library can name a song "Velvet Harbor - Glass
 * Hours": the artist (`artists`) before the dash isn't part of the title.
 */
export function libraryTitleKey(title: string, artists: readonly (string | null | undefined)[] = []): string {
  return remember(CACHES.libraryTitleKey, `${title}\u0000${contextKey(artists)}`, () => libraryTitleKeyNow(title, artists))
}
function libraryTitleKeyNow(title: string, artists: readonly (string | null | undefined)[]): string {
  // "With" the album's artist is no other recording: "Glass Hours (with Velvet Harbor)".
  const withArtist = title.trimEnd().match(/^(.*)[([]([^()[\]]*)[)\]]$/)
  if (withArtist) {
    const words = wordsOf(lower(withArtist[2]))
    const named = artists.filter((a): a is string => !!a).map((a) => wordsOf(lower(a).replace(/&/g, " and ")))
    if (words[0] === "with" && named.some((a) => a.length > 0 && sameWords(a, words.slice(1)))) title = withArtist[1]
  }
  const parts = title.split(/\s+[-–—]\s+/)
  if (parts.length > 1 && !isDashLabel(parts[1]) && artists.some((c) => !!c && titleKey(c) === titleKey(parts[0])))
    return titleKey(parts.slice(1).join(" - "))
  return titleKey(title)
}

/**
 * Whether two title keys name the same song. Only the same key does: "Night" isn't
 * "Nightmare", and "Lights" isn't "Northern Lights". A missed match costs a download; a
 * wrong one hides a song the library doesn't have.
 */
export function sameTitle(a: string, b: string): boolean {
  return !!a && a === b
}

/**
 * Accents on Latin letters, after NFKD: "é" is "e". Marks on other scripts stay, so after NFC
 * "й" isn't "и" and "が" isn't "か".
 */
const LATIN_MARKS = /([A-Za-z\u00c0-\u024f\u1e00-\u1eff])[\u0300-\u036f]+/g

// --- The loose match: main's, less its reviewed mistakes ----------------------------------
//
// Ownership is the exact key above, or main's tolerant match (a title inside the other, so a
// tag nobody listed, "[E]" or "(Official Audio)", doesn't lose a song) less the false
// positives reviewed in fixtures/matching (scripts/matching-fixtures.ts): a title inside a
// word ("Night" in "Nightmare"), and an extra word that names another song ("Again",
// "Pt. 2", "Reprise", "Live"). The server (song_match.rs) and iOS (LibraryCopy) do the same.

/** main's notes in brackets. */
const LOOSE_NOTE = /^\s*(feat|ft\b|featuring|with\b|prod\b)|remaster|explicit|clean|bonus|album version|mono|stereo/i
/** main's version words: a longer title with one of them is another recording. */
const LOOSE_VERSION = /remix|mix|edit|version|live|acoustic|instrumental|demo|rework|vip|dub|extended/
/** Words that make a longer title another song, reviewed as main's mistakes. */
const DISTINCT = new Set(["again", "pt", "part", "reprise", "interlude", "remix", "live", "acoustic", "demo", "instrumental"])

/** main's title key, as words: case, Latin accents, punctuation and bracketed notes don't count. */
export function looseWords(title: string): string[] {
  return remember(CACHES.looseWords, title, () => looseWordsNow(title))
}
function looseWordsNow(title: string): string[] {
  return title
    .normalize("NFKD")
    .toLowerCase()
    .replace(LATIN_MARKS, "$1")
    // A final sigma is a sigma: "ΑΝΕΜΟΣ" is "ανεμος".
    .replace(/ς/g, "σ")
    .normalize("NFC")
    .replace(/['’]/g, "")
    .replace(/\(([^)]*)\)|\[([^\]]*)\]/g, (_, round: string | undefined, square: string | undefined) => {
      const inner = round ?? square ?? ""
      return LOOSE_NOTE.test(inner) && drops(inner) ? "" : ` ${inner} `
    })
    .replace(/&/g, "and")
    .replace(/colour/g, "color")
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean)
    .map(partWord)
}

/**
 * Whether two titles are the same song by main's tolerant rule, less its reviewed mistakes.
 * With `longerA`, only `a` may be the longer one.
 * "Glass Hours" and "Glass Hours [E]" are; "Night" and "Nightmare", or "Glass Hours" and
 * "Glass Hours Again", aren't.
 */
export function looseSame(
  a: string,
  b: string,
  longerA = false,
  artists: readonly (string | null | undefined)[] = [],
): boolean {
  return looseSameForms(looseForm(a), looseForm(b), longerA, namedArtists(artists))
}

/** A title with its loose words, read once: what [`looseSame`] compares. */
type LooseForm = { text: string; words: string[]; key: string }
const looseForm = (text: string): LooseForm => {
  const words = looseWords(text)
  return { text, words, key: words.join("") }
}
const namedArtists = (artists: readonly (string | null | undefined)[]) =>
  artists.filter((x): x is string => !!x).map((x) => wordsOf(lower(x).replace(/&/g, " and "))).filter((w) => w.length > 0)

function looseSameForms(fa: LooseForm, fb: LooseForm, longerA: boolean, named: string[][]): boolean {
  const ka = fa.key
  const kb = fb.key
  if (!ka || !kb) return false
  if (ka === kb) return true
  // `longerA`: only `a` may have the extra words.
  if (longerA && ka.length < kb.length) return false
  const aLong = ka.length >= kb.length
  const long = aLong ? ka : kb
  const short = aLong ? kb : ka
  // main's rule, the cheap tests first.
  if (!long.includes(short) || (short.length < 8 && [...short].length < 4)) return false
  if (LOOSE_VERSION.test(long.replace(short, ""))) return false
  const words = aLong ? fa.words : fb.words
  if (!onlyDecorated(aLong ? fa.text : fb.text, aLong ? fb.text : fa.text, named)) return false
  // Less its mistakes: the shorter title must be whole words of the longer, and what's left
  // must not name another song.
  const starts: number[] = []
  let at = 0
  for (const w of words) {
    starts.push(at)
    at += w.length
  }
  const edges = new Set([...starts, at])
  for (let i = long.indexOf(short); i >= 0; i = long.indexOf(short, i + 1)) {
    const end = i + short.length
    if (!edges.has(i) || !edges.has(end)) continue
    const rest = words.filter((_, w) => starts[w] < i || starts[w] >= end)
    if (!rest.some((w) => DISTINCT.has(w))) return true
  }
  return false
}

const lower = (text: string) =>
  text.normalize("NFKD").toLowerCase().replace(LATIN_MARKS, "$1").replace(/ς/g, "σ").normalize("NFC")
/** "Pt" is "part": "Tide, Pt. 2" is "Tide, Part 2". */
const partWord = (w: string) => (w.toLowerCase() === "pt" ? "part" : w)
const wordsOf = (text: string) => text.split(/[^\p{L}\p{N}]+/u).filter(Boolean).map(partWord)

/** Letters before a number that name a version or a part: "V2", "Rev2", "Mk2", "No2", "Pt2". */
const SIGNIFICANT = new Set(["v", "ver", "rev", "mk", "no", "act", "pt", "part", "vol", "op"])

/** A word that only numbers or files a song: "01", "Track01", "D1". "Pt2" is a part, "D960" a work. */
function filing(word: string): boolean {
  const letters = (word.match(/^[a-zA-Z]*/)?.[0] ?? "").toLowerCase()
  const digits = word.slice(letters.length)
  if (
    VERSION_WORDS.has(letters) ||
    SIGNIFICANT.has(letters) ||
    NOT_CATALOGUE.some((v) => v.length > 1 && letters.includes(v)) ||
    (WORK_NUMBERS.has(letters) && letters !== "d") ||
    (letters === "d" && digits.length > 2)
  )
    return false
  if (/^0\d+$/.test(word)) return true
  return /^[a-zA-Z]{1,5}\d{1,3}$/.test(word)
}

const sameWords = (a: string[], b: string[]) => a.length === b.length && a.every((w, i) => w === b[i])

/** A bracket that only decorates a title: a note, the artist (also "with" them) or a number ("(01)"). */
function decoration(inner: string, artists: string[][]): boolean {
  const words = wordsOf(inner.toLowerCase())
  const withArtist = words[0] === "with" && artists.some((a) => sameWords(a, words.slice(1)))
  return (
    drops(inner) || artists.some((a) => sameWords(a, words)) || withArtist || (words.length > 0 && words.every(filing))
  )
}

/** A trailing dash segment that isn't part of the title: a featured artist, a label ("2011 Remaster") or only tags. */
function tailDrops(part: string): boolean {
  return remember(CACHES.tailDrops, part, () => tailDropsNow(part))
}
function tailDropsNow(part: string): boolean {
  const lowered = part.trim().toLowerCase()
  const first = lowered.split(/[^\p{L}\p{N}]/u)[0]
  return (["feat", "ft", "featuring"].includes(first) && plainCredit(lowered)) || isDashLabel(part) || isQuality(lowered) || onlyTags(wordsOf(lowered))
}

/** A title's words once its decorations are out: brackets that only decorate, dash labels, a featured artist ("ft Bo Rix"). */
function coreWords(title: string, artists: string[][]): string[] {
  const kept = lower(title)
    .replace(/['’]/g, "")
    .replace(/\(([^)]*)\)|\[([^\]]*)\]|\{([^}]*)\}/g, (_, ...inner: (string | undefined)[]) => {
      const text = inner[0] ?? inner[1] ?? inner[2] ?? ""
      return decoration(text, artists) ? " " : ` ${text} `
    })
  const parts = dashParts(kept)
  while (parts.length > 1 && isDashLabel(parts.at(-1) ?? "")) parts.pop()
  const words = wordsOf(parts.join(" ").replace(/&/g, " and ").replace(/colour/g, "color"))
  const cut = words.findIndex((w, i) => i > 0 && (w === "ft" || w === "feat" || w === "featuring"))
  const core = cut > 0 && plainCredit(words.slice(cut).join(" ")) ? words.slice(0, cut) : words
  // A trailing "2011 Remaster" without a dash or brackets.
  const n = core.length
  return n > 2 && /^\d{4}$/.test(core[n - 2]) && /^remaster(ed)?$/.test(core[n - 1]) ? core.slice(0, n - 2) : core
}

/** Split on a dash that's a word of its own, as the server's `dash_parts`. */
const dashParts = (text: string) =>
  text
    .split(/\s+/)
    .filter(Boolean)
    .join(" ")
    .split(/(?:^| )[-–—](?= |$)/)
    .map((p) => p.trim())

/**
 * Whether the longer title only decorates the shorter: every word beyond the shorter's is a
 * decoration. "Love Song" isn't "Love"; "Glass Hours (Official Audio)" and "Track01 Glass
 * Hours" are "Glass Hours". One whole dash segment before the title may be an artist; one after
 * it is the title's own ("Love - Song") unless it's the artist or tags, which `coreWords` sees to.
 */
function onlyDecorated(long: string, short: string, artists: string[][]): boolean {
  const parts = dashParts(long)
  const longs = [long]
  if (parts.length > 1) {
    if (!VERSION_TAIL.test(parts[0])) longs.push(parts.slice(1).join(" - "))
  }
  return longs.some((l) => decorates(l, short, artists))
}

function decorates(long: string, short: string, artists: string[][]): boolean {
  const [lw, sw] = [coreWords(long, artists), coreWords(short, artists)]
  const key = sw.join("")
  if (!key) return false
  // What's left either side: numbers, or the artist.
  const aside = (words: string[]) => {
    const left = words.filter((w) => !filing(w))
    return left.length === 0 || artists.some((a) => sameWords(a, left))
  }
  for (let i = 0; i < lw.length; i++) {
    let joined = ""
    let end = i
    while (end < lw.length && joined.length < key.length) joined += lw[end++]
    if (joined === key && aside(lw.slice(0, i)) && aside(lw.slice(end))) return true
  }
  return false
}

/** Words that make a bracket name another recording or another song: it stays in a bare key. */
const KEEPS = new Set([
  ...DISTINCT,
  ...["mix", "edit", "version", "rework", "vip", "dub", "extended", "session", "sessions", "unplugged"],
  ...["sped", "slowed", "orchestral", "karaoke", "cappella", "acapella", "stripped", "cover", "piano", "reverb", "nightcore"],
  ...["intro", "outro", "recorded", "rerecorded", "8d", "take", "takes", "outtake", "alternate", "alt", "rehearsal", "skit"],
])

/** Words that name another song, not another recording: the loose match and the keys see to them. */
const SONG_WORDS = new Set(["again", "pt", "part"])

/**
 * The words that name another recording, in brackets or dash tails that aren't only tags:
 * "Lanterns (MTV Unplugged)" has "unplugged", "Lanterns - Live" has "live", "Lanterns [E]" and
 * "Live (Official Audio)" have none. Two titles that differ in these are other recordings.
 */
export function recordingMarks(title: string, artists: readonly (string | null | undefined)[] = []): string {
  return remember(CACHES.recordingMarks, `${title}\u0000${contextKey(artists)}`, () => recordingMarksNow(title, artists))
}
function recordingMarksNow(title: string, artists: readonly (string | null | undefined)[]): string {
  const marks = new Set<string>()
  // In a bracket every word counts; in a dash tail, which may be the title's own, version words.
  const add = (text: string, every: boolean) => {
    for (const w of wordsOf(text.toLowerCase())) if (every || (KEEPS.has(w) && !SONG_WORDS.has(w))) marks.add(w)
  }
  const named = artists.filter((a): a is string => !!a).map((a) => wordsOf(lower(a).replace(/&/g, " and "))).filter((w) => w.length > 0)
  const outside = title.replace(/\(([^)]*)\)|\[([^\]]*)\]|\{([^}]*)\}/g, (_, ...inner: (string | undefined)[]) => {
    const text = inner[0] ?? inner[1] ?? inner[2] ?? ""
    // Nor is a bracket naming the artist or a number: "Glass Hours (Velvet Harbor)", "(01)".
    if (!decoration(text, named)) add(text, true)
    return " "
  })
  // A leading artist isn't a tail: "Velvet Harbor - Live Wire" has none.
  const parts = outside.split(/\s+[-–—]\s+/)
  if (parts.length > 1 && artists.some((a) => !!a && titleKey(a) === titleKey(parts[0]))) parts.shift()
  for (const part of parts.slice(1)) if (!isDashLabel(part)) add(part, false)
  return [...marks].sort().join(" ")
}

/**
 * A title with every bracket ("()", "[]", "{}") that's only a note taken out, so "Glass Hours
 * {Explicit}" and "Glass Hours [E]" are both "Glass Hours". "(Live)", "(Reimagined)", "(Part II)"
 * and "(2)" stay.
 */
export function bareTitle(title: string): string {
  return remember(CACHES.bareTitle, title, () => bareTitleNow(title))
}
function bareTitleNow(title: string): string {
  return title.replace(/\(([^)]*)\)|\[([^\]]*)\]|\{([^}]*)\}/g, (group: string, ...inner: (string | undefined)[]) => {
    return drops(inner[0] ?? inner[1] ?? inner[2] ?? "") ? " " : group
  })
}

/**
 * The spellings of a title the loose match tries: as it is, without a leading artist
 * (`artists`) or trailing labels ("- 2011 Remaster", "- Single"), and either one bare.
 */
function looseForms(title: string, artists: readonly (string | null | undefined)[]): string[] {
  return remember(CACHES.looseForms, `${title}\u0000${contextKey(artists)}`, () => looseFormsNow(title, artists))
}
function looseFormsNow(title: string, artists: readonly (string | null | undefined)[]): string[] {
  const parts = title.split(/\s+[-–—]\s+/)
  if (parts.length > 1 && artists.some((a) => !!a && titleKey(a) === titleKey(parts[0]))) parts.shift()
  while (parts.length > 1 && isDashLabel(parts.at(-1) ?? "")) parts.pop()
  // A trailing "2011 Remaster" without a dash or brackets.
  const core = parts.join(" - ").replace(/^(\S.*\S)\s+\d{4}\s+remaster(ed)?\s*$/i, "$1")
  return [...new Set([title, core, bareTitle(title), bareTitle(core)])]
}

/**
 * The readings of a file name the match tries. `titles`: this reading's guesses
 * ([`fileTitles`]), held to the exact and bare keys. `loose`: main's reading ([`looseTitle`])
 * and the whole name, for main's tolerant match ("Track01 Title - 2011 Remaster"). The
 * guesses are pieces of the name, too loose for a tolerant match: "Velvet Harbor" is one.
 */
export function fileReadings(
  fileName: string,
  context: readonly (string | null | undefined)[] = [],
): { titles: string[]; loose: string[] } {
  return remember(CACHES.fileReadings, `${fileName}\u0000${contextKey(context)}`, () => fileReadingsNow(fileName, context))
}
function fileReadingsNow(
  fileName: string,
  context: readonly (string | null | undefined)[],
): { titles: string[]; loose: string[] } {
  const dot = fileName.lastIndexOf(".")
  // A file that isn't audio is only its name: "Glass Hours.jpg" is no song.
  if (dot <= 0 || !AUDIO.has(fileName.slice(dot + 1).toLowerCase())) return { titles: [fileName], loose: [] }
  // The whole name, less the album and artist it starts with: "Velvet Harbor - Glass Hours - 01
  // - Sundial" isn't the song "Glass Hours".
  const parts = fileName.slice(0, dot).replace(/_/g, " ").trim().split(/\s+[-–—]\s+/)
  while (parts.length > 1 && context.some((c) => !!c && titleKey(c) === titleKey(parts[0]))) parts.shift()
  const stem = parts.join(" - ")
  return { titles: fileTitles(fileName, context), loose: [...new Set([looseTitle(fileName), stem])] }
}

/**
 * How a title is a library song: 1 by the exact key, 2 the same once tag brackets are out
 * ("{Explicit}" is "[E]"), 3 by main's tolerant match less its reviewed mistakes, 0 not.
 * `tiers` limits which are tried. `artists`: the album's artist, who can lead a tag-less title.
 */
export function songMatch(
  title: string,
  library: string,
  artists: readonly (string | null | undefined)[] = [],
  tiers: readonly number[] = [1, 2, 3],
): 0 | 1 | 2 | 3 {
  return readingMatch(reading(title, artists), songForms(library, artists), namedArtists(artists), tiers)
}

/** A title read once for every song it's held to: its keys, recording marks and loose forms. */
export type Reading = { key: string; bare: string; marks: string; raw: LooseForm; forms: LooseForm[] }
/** A library song read once for every file held to it. */
export type SongForms = { key: string; bare: string; marks: string; raw: LooseForm; forms: LooseForm[]; named: string[][] }

/** The key now, the rest when a match first needs it: most files are settled by their key. */
function reading(title: string, artists: readonly (string | null | undefined)[]): Reading {
  let bare: string | undefined
  let marks: string | undefined
  let raw: LooseForm | undefined
  let forms: LooseForm[] | undefined
  return {
    key: titleKey(title),
    get bare() {
      return (bare ??= titleKey(bareTitle(title)))
    },
    get marks() {
      return (marks ??= recordingMarks(title, artists))
    },
    get raw() {
      return (raw ??= looseForm(title))
    },
    get forms() {
      return (forms ??= looseForms(title, artists).map(looseForm))
    },
  }
}

/** A library song's forms; `artists`: the album's artist, who can lead a tag-less title. */
export function songForms(library: string, artists: readonly (string | null | undefined)[] = []): SongForms {
  return {
    key: libraryTitleKey(library, artists),
    bare: libraryTitleKey(bareTitle(library), artists),
    marks: recordingMarks(library, artists),
    raw: looseForm(library),
    forms: looseForms(library, artists).map(looseForm),
    named: namedArtists(artists),
  }
}

function readingMatch(r: Reading, s: SongForms, named: string[][], tiers: readonly number[]): 0 | 1 | 2 | 3 {
  if (tiers.includes(1) && r.key && r.key === s.key) return 1
  const bareSame = tiers.includes(2) && !!r.bare && r.bare === s.bare
  // Only the bare key can still match, and it doesn't: no need to read the marks.
  if (!bareSame && !tiers.includes(3)) return 0
  // Past the exact key, two titles that name other recordings never match: "Lanterns [E]"
  // isn't "Lanterns (Sped Up)".
  if (r.marks !== s.marks) return 0
  if (bareSame) return 2
  if (!tiers.includes(3)) return 0
  // main's own match on the titles as they are; on their tidier forms, only the title read
  // from the file may have extra words (an artist, a tag), never the library's: "Flares [FLAC]"
  // isn't "Northern Flares" where main didn't say so.
  if (looseSameForms(r.raw, s.raw, false, named)) return 3
  return s.forms.some((l) => r.forms.some((f) => looseSameForms(f, l, true, named))) ? 3 : 0
}

/** A file name read once for every song it's held to, knowing the album's artist and title. */
export type FileForms = { titles: Reading[]; loose: Reading[] }
export function fileForms(fileName: string, context: readonly (string | null | undefined)[] = []): FileForms {
  // The same rip turns up from many peers: its files are read once.
  return remember(CACHES.fileForms, `${fileName}\u0000${contextKey(context)}`, () => fileFormsNow(fileName, context))
}
function fileFormsNow(fileName: string, context: readonly (string | null | undefined)[]): FileForms {
  const { titles, loose } = fileReadings(fileName, context)
  const artists = context.slice(0, 1)
  return {
    titles: titles.map((t) => reading(t, artists)),
    loose: loose.map((t) => reading(t, artists)),
  }
}

/** Whether a file's exact key is a song's: tier 1 of [`fileMatch`], by the keys alone. */
export const exactly = (file: FileForms, song: SongForms) => !!song.key && file.titles.some((t) => t.key === song.key)

/** [`fileMatch`] on forms read once. */
export function formsMatch(file: FileForms, song: SongForms): 0 | 1 | 2 | 3 {
  let best: 0 | 1 | 2 | 3 = 0
  for (const t of file.titles) {
    const tier = readingMatch(t, song, song.named, [1, 2])
    if (tier && (!best || tier < best)) best = tier
  }
  if (best) return best
  return file.loose.some((t) => readingMatch(t, song, song.named, [3]) === 3) ? 3 : 0
}

/** Letters and digits only, as the keys spell them. */
const spelled = (text: string) => lower(text).replace(/&/g, "and").replace(/[^\p{L}\p{N}]+/gu, "")
/** Whether `needle`'s letters come in `hay` in order (by code unit, which only errs towards yes). */
const within = (needle: string, hay: string) => {
  if (hay.includes(needle)) return true
  let at = 0
  for (let i = 0; i < needle.length; i++) {
    at = hay.indexOf(needle[i], at)
    if (at < 0) return false
    at++
  }
  return true
}

/**
 * Whether an artist or album can change how a file reads. A file's readings only ever compare
 * the context with pieces of its own name, so a name that doesn't hold the context's letters in
 * order reads as if it weren't known: one reading then serves every track of a compilation.
 * `name`: [`spelledName`] of the file; `known`: [`spellings`] of the artist or album.
 */
export const bearsOn = (name: string, known: readonly string[]) => known.some((k) => within(k, name))
/** A file name as [`bearsOn`] reads it. */
export const spelledName = spelled
/** An artist or album as [`bearsOn`] reads it: its key and its words, "Pt" also as written. */
export function spellings(known: string): string[] {
  const keys = [titleKey(known), wordsOf(lower(known).replace(/&/g, " and ")).join("")]
  return [...keys, ...keys.map((k) => k.replace(/part/g, "pt"))]
}

/** How a file is a library song, as [`songMatch`]: the best of its readings. */
export function fileMatch(
  fileName: string,
  library: string,
  context: readonly (string | null | undefined)[] = [],
): 0 | 1 | 2 | 3 {
  return formsMatch(fileForms(fileName, context), songForms(library, context.slice(0, 1)))
}

/** main's reading of a file name (main's `parseTrackName`): what the loose match compares. */
export function looseTitle(fileName: string): string {
  const dot = fileName.lastIndexOf(".")
  const extension = dot > 0 ? fileName.slice(dot + 1).toLowerCase() : ""
  if (!AUDIO.has(extension)) return fileName
  const raw = fileName.slice(0, dot).trim()
  const scene = !raw.includes(" ") ? raw.match(/^(\d{1,3})-([^-].*)$/) : null
  if (scene) {
    const parts = scene[2].split("-").map((p) => p.replace(/_/g, " ").trim()).filter(Boolean)
    const title = parts.length > 1 ? parts.slice(1).join(" - ") : parts[0]
    if (title) return title
  }
  const stem = raw.replace(/_/g, " ").trim()
  const parts = stem.split(/\s+-\s+/)
  const numberIndex = parts.findIndex((p) => /^\d{1,3}$/.test(p.trim()))
  if (numberIndex >= 0 && numberIndex < parts.length - 1) return parts.slice(numberIndex + 1).join(" - ")
  const vinyl = stem.match(/^([A-H]\d{1,2})[\s.\-)]+(.+)$/)
  if (vinyl) return vinyl[2]
  const numbered = stem.match(/^(?:(\d)[-.])?(\d{1,3})[\s.\-)]+(.+)$/)
  if (numbered) return numbered[3].replace(/^[-.\s]+/, "")
  return parts.at(-1) ?? stem
}

/** Folder names that say where music is kept, not who made it. */
const GENERIC_FOLDERS =
  /^(@@\w+|music|musik|musique|mp3s?|flacs?|lossless|albums?|downloads?|complete|shared?|soulseek|slsk|new|misc|various|va|library|media|audio|collection)$/i

/**
 * The artist a shared folder's parent names, unless it's just a storage folder like
 * "Music" or "FLAC", which would send lookups (lyrics, artwork) to the wrong place.
 */
export function artistFromFolder(parent: string | null | undefined): string | null {
  const name = parent?.trim()
  if (!name || GENERIC_FOLDERS.test(name)) return null
  return name
}

/** An album name from a folder: "2001 - Toxicity [FLAC]" → "Toxicity". */
export function albumFromFolder(folder: string): string {
  const cleaned = folder
    .replace(/^\(?\d{4}\)?\s*[-–.]\s*/, "")
    .replace(/\s*[[(](?:\d{4}|flac|mp3|320|v0|web|cd|vinyl|24[- ]?bit|16[- ]?bit|lossless)[^\])]*[\])]\s*/gi, " ")
    .trim()
  return cleaned || folder
}
