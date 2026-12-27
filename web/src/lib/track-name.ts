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
    const parts = scene[2].split("-").map((p) => p.replace(/_/g, " ").trim()).filter(Boolean)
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
  /\b(live|remix|mix|edit|acoustic|instrumental|demo|reprise|version|session|unplugged|rework|dub|extended|karaoke|cappella|stripped|cover)\b/i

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
      // "03 - Glass Hours - Glass Hours Again": what's left is the album's name, not the title,
      // unless what's dropped is a name the context knows ("03 Glass Hours - Velvet Harbor").
      const before = rest.slice(0, -1).join(" - ")
      const known = (part: string) => context.some((c) => !!c && titleKey(c) === titleKey(part))
      const tail = rest.at(-1) ?? ""
      if (!VERSION_TAIL.test(tail) && (!known(before) || known(tail))) titles.push(before)
    }
  }
  return [...new Set(titles.filter(Boolean))]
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

/** Bracketed words that are notes, not part of the song's name: "(feat. …)", "[2011 Remaster]". */
const NOTE = /^\s*(feat|ft\b|featuring|with\b|prod\b|from\b|taken from\b)|remaster|explicit|clean|bonus|album version|mono|stereo/i

/** A dash tail that only labels the recording: "- 2011 Remaster", "- 24 Bit Remaster", "- Mono". */
const DASH_LABEL =
  /^\s*((\d{4}\s+)?(\d{2}[\s-]?bit\s+)?(digital(ly)?\s+)?(remaster(ed)?|explicit|clean|mono|stereo|bonus track|album version)(\s+(version|\d{4}))?|(taken\s+)?from\s+\S.*)\s*$/i

/** A dash tail that's only labels: "2011 Remaster [24-96]", "[FLAC]", "24 Bit Remaster". */
function isDashLabel(part: string): boolean {
  const bare = part.replace(/\(([^)]*)\)|\[([^\]]*)\]/g, (group: string, round?: string, square?: string) => {
    const inner = round ?? square ?? ""
    return NOTE.test(inner) || isQuality(inner) ? " " : group
  })
  if (!bare.trim()) return bare !== part
  return DASH_LABEL.test(bare) || isQuality(bare)
}

const FORMATS = new Set(["flac", "mp3", "alac", "aac", "wav", "ogg", "opus", "m4a", "aiff", "dsd", "mqa"])
const QUALITY_WORDS = new Set(["hq", "hires", "lossless", "web", "cd", "vinyl", "v0", "v2"])
const isNumber = (w: string | undefined) => !!w && /^\d{2,3}(\.\d)?$/.test(w)

/**
 * A tag that only says how the file was made: "24-96", "24bit-96kHz", "FLAC", "320kbps",
 * "HQ", "Hi-Res", a year. The server and iOS read it word by word the same way.
 */
export function isQuality(text: string): boolean {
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
  return title
    .normalize("NFKD")
    .toLowerCase()
    .replace(/[\u0300-\u036f]/g, "")
    // Marks of other scripts stay with their letter: "が" isn't "か".
    .normalize("NFC")
    .replace(/\(([^)]*)\)|\[([^\]]*)\]/g, (_, round: string | undefined, square: string | undefined) => {
      const inner = round ?? square ?? ""
      return NOTE.test(inner) || isQuality(inner) ? "" : ` ${inner} `
    })
    .split(/\s+[-–—]\s+/)
    .filter((part, i) => i === 0 || !isDashLabel(part))
    .join(" ")
    .replace(/\s(feat\.?|ft\.|featuring)\s.*$/, "")
    .replace(/&/g, "and")
    .replace(/colour/g, "color")
    .replace(/[^\p{L}\p{N}]+/gu, "")
}

/**
 * The key of a library song's title. A tag-less library can name a song "Velvet Harbor - Glass
 * Hours": the artist (`artists`) before the dash isn't part of the title.
 */
export function libraryTitleKey(title: string, artists: readonly (string | null | undefined)[] = []): string {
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
