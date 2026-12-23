/**
 * Why something didn't work, in plain words: one short line, the person first ("anna is offline",
 * "SpotiFLAC couldn't find it"), instead of the server's or the transfer's own sentence
 * ("Gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall").
 * A plain line the server sends itself always wins. Text that would only say what the screen
 * already shows ("5 copies didn't work out", "It's already downloading") says nothing.
 * The same table as iOS PlainReason.swift.
 */

/** One reason, split so rows can group by it ("anna, bob: offline"). */
export type Said = {
  /** Who it's about: a Soulseek user or the downloader. Null when it's about nobody. */
  who: string | null
  /** Why, without the name ("offline", "couldn't find it"). */
  why: string
  /** The whole line ("anna is offline"). */
  line: string
}

export type PlainOptions = {
  /** The server's own plain line, when it sends one. */
  plain?: string | null
  /** The outside downloader's name, for its misses. */
  downloader?: string | null
  /** The username the text is about, to keep its case. */
  who?: string | null
}

/** The line for `raw`, or null when there's nothing worth saying. */
export function plainLine(raw: string | null | undefined, options: PlainOptions = {}): string | null {
  return plainSaid(raw, options)?.line ?? null
}

export function plainSaid(raw: string | null | undefined, options: PlainOptions = {}): Said | null {
  const { downloader = null, who: hint = null } = options
  const plain = clean(options.plain)
  if (plain) return { who: null, why: plain, line: capitalised(plain) }
  let text = clean(raw)
  if (!text) return null
  // "Gave up after 5 tries: …": the tries are noise, the last reason is the news.
  const gaveUp = match(text, /^gave up after \d+ tries?: (.+)$/i)
  if (gaveUp) text = gaveUp[0]
  if (text.endsWith(".")) text = text.slice(0, -1)

  const person = (name: string, why: string, line?: string): Said => {
    const shown = hint && hint.toLowerCase() === name.toLowerCase() ? hint : name
    return { who: shown, why, line: line === undefined ? `${shown} ${why}` : shown + line }
  }
  const thing = (line: string): Said => ({ who: null, why: lowerFirst(line), line })
  const missed = (name: string | null, lastLine: string | null | undefined): Said => {
    const who = downloader ?? name ?? "The downloader"
    const said = clean(lastLine)
    if (!said || isNotFound(said)) return person(who, "couldn't find it")
    const why = firstLine(said).replace(/^[. ]+|[. ]+$/g, "")
    return person(who, "failed", ` failed: ${why}`)
  }

  let m: string[] | null
  // Soulseek transfers (delune-soulseek: connection.rs, transfer.rs, upload.rs).
  if ((m = match(text, /^couldn't connect to (.+?)(?:; they may be offline or behind a firewall| to send the file)?$/i)))
    return person(m[0], "offline", " is offline")
  if ((m = match(text, /^(.+?) didn't answer in time$/i))) return person(m[0], "didn't answer")
  if ((m = match(text, /^(.+?) accepted but never started sending$/i))) return person(m[0], "never started sending")
  if ((m = match(text, /^the transfer from (.+?) dropped(?: \(.*\))?$/i)))
    return person(m[0], "connection dropped", "'s connection dropped")
  if ((m = match(text, /^(.+?)'s upload failed$/i))) return person(m[0], "couldn't send it")
  if ((m = match(text, /^the connection to (.+?) closed$/i))) return person(m[0], "hung up")
  if ((m = match(text, /^(.+?) declined: (.+)$/i))) {
    const why = m[1].toLowerCase()
    if (why.includes("not shared")) return person(m[0], "stopped sharing it")
    if (why.includes("banned")) return person(m[0], "doesn't share with you")
    if (["too many", "queue", "megabytes", "limit"].some((w) => why.includes(w)))
      return person(m[0], "queue is full", "'s queue is full")
    return person(m[0], "said no")
  }
  if ((m = match(text, /^there's no soulseek user called (.+)$/i))) return person(m[0], "gone", " is gone")
  if (/not connected to soulseek|soulseek-unavailable|soulseek isn't connected/i.test(text))
    return thing("Soulseek isn't connected")
  // A safety fact: the music folder is the problem, not the copy.
  if (/^couldn't save the file/i.test(text)) return thing("Couldn't save to your music folder")

  // Hunts and downloads (delune-server: hunts.rs, downloads.rs).
  if (/^(the download was abandoned|stopped|stopped from downloads)$/i.test(text)) return thing("Stopped")
  if (/^nothing arrived for half an hour$/i.test(text)) return thing("Stalled for 30 minutes")
  if (/^it was removed from downloads$/i.test(text)) return thing("Removed from Downloads")
  if (/^a file couldn't be downloaded$/i.test(text)) return thing("A track failed")
  if (/^delune restarted before this finished/i.test(text)) return thing("Interrupted by a restart")
  if (/^its album hunt is on it$/i.test(text)) return thing("Already being fetched")
  if (isSilent(text)) return null

  // The outside downloader (delune-server: external.rs).
  if (/isn't on deezer/i.test(text)) return thing("Not on Deezer")
  if ((m = match(text, /^not found with (.+)$/i))) return missed(m[0], null)
  if (/^the command didn't leave any music behind$/i.test(text)) return missed(null, null)
  if ((m = match(text, /^(.+?) finished(?: \([^)]*\))? but left no files(?:\. last line: (.*))?$/i)))
    return missed(m[0], m[1] ?? null)
  if ((m = match(text, /^(.+?) stopped \([^)]*\)(?:\.? last line: (.*))?$/i))) {
    // Its last line says why, more often than not; without one it simply failed.
    if (m.length > 1) return missed(m[0], m[1])
    return person(downloader ?? m[0], "failed")
  }
  if (downloader && (m = match(text, /^(.+?): (.+)$/i)) && m[0].toLowerCase() === downloader.toLowerCase())
    return missed(m[0], m[1])

  // The app's own words for the server's answers.
  if (/^you don't have permission/i.test(text)) return thing("Not allowed")
  if (/^that isn't there any more$/i.test(text)) return thing("Gone")
  if (/^your server is busy/i.test(text)) return thing("Server's busy")
  if (/^(something went wrong on your server|that didn't work\. try again)$/i.test(text))
    return thing("Something went wrong")

  // Anything else is already someone's words: one line of it, as it was (so a line that's plain
  // already comes back the same).
  const line = firstLine(text)
  return { who: null, why: lowerFirst(line), line }
}

/** Says what the screen shows already, or nothing a person can act on: no line at all. */
export function isSilent(raw: string): boolean {
  return (
    /^\d+ (copy|copies) didn't work out\.?$/i.test(raw) ||
    /already downloading, or found a copy|already being handed over|no downloader is set up|download isn't running|already running or finished|isn't waiting for a turn/i.test(
      raw,
    )
  )
}

/** A downloader's last line that only says it found nothing (iOS, plus the server's "no tracks found" and "unable to find", external.rs). */
export function isNotFound(line: string): boolean {
  return /no results|no tracks found|not available|not found|couldn't find|could not find|unable to find|no match|nothing found|^0 results/i.test(line)
}

export const lowerFirst = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

function clean(text: string | null | undefined): string | null {
  const trimmed = text?.trim()
  return trimmed ? trimmed : null
}

function firstLine(text: string): string {
  const line = text.split(/[\r\n]+/).find(Boolean) ?? text
  return line.length > 120 ? `${line.slice(0, 119)}…` : line
}

const capitalised = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

/** The capture groups of `pattern` in `text`, or null when it doesn't match. Groups that didn't take part are left out at the end. */
function match(text: string, pattern: RegExp): string[] | null {
  const found = pattern.exec(text)
  if (!found) return null
  const groups: string[] = []
  for (const group of found.slice(1)) {
    if (group === undefined) break
    groups.push(group)
  }
  return groups
}
