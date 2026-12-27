import type { AttemptOutcome, HuntAttempt, IntegrationDownloader, Provider } from "@/lib/api.generated"
import {
  type Hunt,
  type HuntViewer,
  canFetch,
  fallbackMissed,
  freeLabel,
  huntControls,
  huntLabel,
  isActive,
  isBusy,
  mayGetFree,
  mayPickCopies,
  plainMissed,
} from "@/lib/hunts"
import { lowerFirst, plainLine, plainSaid } from "@/lib/plain-reason"

/** Who's looking at the hunt: what they may do, and whose it is. */
export type PlanViewer = HuntViewer & { username: string; admin: boolean }

/** The one big button. `none`: busy, or the copies are the list. */
export type Primary =
  | { kind: "none" }
  | { kind: "review" }
  /** A free copy delune can fetch. */
  | { kind: "get-free" }
  /** A free copy that's only on Bandcamp. */
  | { kind: "open-bandcamp" }
  | { kind: "fetch"; name: string }
  | { kind: "search-again" }
  /** No FLAC anywhere: show the lossy copies in place. */
  | { kind: "get-lossy" }

/** What ⋯ holds, in this order. */
export type MenuItem =
  | { kind: "search-again" }
  | { kind: "fetch"; name: string }
  /** The downloader, once it has missed. */
  | { kind: "fetch-again"; name: string }
  /** One integration by hand: "Fetch with Deezer". */
  | { kind: "fetch-with"; provider: Provider; name: string }
  | { kind: "find-on-soulseek" }
  | { kind: "get-lossy" }
  /** Turn down a free copy. */
  | { kind: "not-now" }
  | { kind: "stop" }

/** The line under the status: `failed` is a tap that didn't go (red); otherwise what the hunt found out (quiet). */
export type Reason = { text: string; failed: boolean }

/** One line of the tried copies: who, and the one reason they share (empty when the line above says it). */
export type Tried = { names: string[]; why: string }

export type HuntPlan = {
  primary: Primary
  menu: MenuItem[]
  status: string
  reason: Reason | null
  tried: Tried[]
  /** "Tried 5 copies": every copy that didn't work out. */
  triedCount: number
}

/** Copies that were tried and didn't work out. */
export const failedAttempts = (hunt: Hunt) =>
  hunt.attempts.filter((a) => a.outcome !== "running" && a.outcome !== "ready")

/**
 * What a hunt shows one person, decided from the hunt alone so it can be tested (iOS
 * HuntSheetPlan): one big button for its state, the rest under ⋯, one status line, at most one
 * reason line, and the copies it tried, grouped by why. `fetchWith` is the downloader this person
 * may use (`fetchWithName`); `refused` is why a tap here didn't go.
 */
export function huntPlan(
  hunt: Hunt,
  me: PlanViewer,
  fetchWith: string | null,
  refused?: string | null,
  integrations: readonly IntegrationDownloader[] = [],
): HuntPlan {
  const controls = huntControls(me, hunt)
  const placeholder = hunt.id.startsWith("starting:")
  const offer = mayGetFree(me, hunt) ? hunt.free_offer : null
  const downloader = canFetch(hunt) ? fetchWith : null
  const missed = fallbackMissed(hunt) !== null || hunt.fallback_tried

  let primary: Primary
  if (placeholder || isBusy(hunt)) primary = { kind: "none" }
  else if (offer) primary = { kind: offer.source === "bandcamp" ? "open-bandcamp" : "get-free" }
  else if (hunt.status === "review" && controls.review) primary = { kind: "review" }
  else if (controls.pick) primary = { kind: "none" }
  else if (controls.anyway) primary = { kind: "get-lossy" }
  else if (downloader && hunt.status === "watching" && !missed) primary = { kind: "fetch", name: downloader }
  else if (controls.retry) primary = { kind: "search-again" }
  else primary = { kind: "none" }

  const menu: MenuItem[] = []
  if (controls.retry && primary.kind !== "search-again" && !placeholder) menu.push({ kind: "search-again" })
  if (downloader && primary.kind !== "fetch" && !placeholder)
    menu.push(missed ? { kind: "fetch-again", name: downloader } : { kind: "fetch", name: downloader })
  if (canFetch(hunt) && !placeholder && !hunt.only_missing)
    for (const i of integrations) menu.push({ kind: "fetch-with", provider: i.provider, name: i.name })
  if (controls.findByHand) menu.push({ kind: "find-on-soulseek" })
  if (controls.anyway && primary.kind !== "get-lossy") menu.push({ kind: "get-lossy" })
  if (offer) menu.push({ kind: "not-now" })
  if (isActive(hunt) && !placeholder) menu.push({ kind: "stop" })

  const status = hunt.free_offer ? freeLabel(hunt.free_offer) : huntLabel(hunt, me)
  const reason = huntReason(hunt, status, refused)
  const failed = mayPickCopies(me) ? failedAttempts(hunt) : []
  return { primary, menu, status, reason, tried: groupTried(failed, reason?.text ?? null), triedCount: failed.length }
}

/**
 * One reason line, in plain words: a tap that didn't go, else why the downloader missed, else the
 * hunt's own note. Never what the status or the tried copies already say.
 */
export function huntReason(hunt: Hunt, status: string, refused?: string | null): Reason | null {
  const downloader = fallbackMissed(hunt)
  const refusal = plainLine(refused, { downloader })
  const missed = plainMissed(hunt)
  const note = !hunt.free_offer && !isBusy(hunt) ? plainLine(hunt.message, { downloader }) : null
  const found = refusal
    ? { text: refusal, failed: true }
    : missed
      ? { text: missed, failed: false }
      : note
        ? { text: note, failed: false }
        : null
  if (!found || found.text.toLowerCase() === status.toLowerCase()) return null
  return found
}

/** How a copy went, in a few words, when it gave no reason (iOS AttemptOutcome.label). */
const OUTCOME: Record<AttemptOutcome, string> = {
  running: "Trying it now",
  failed: "Didn't download",
  stalled: "Stalled",
  faulty: "Not the whole album",
  ready: "Went to Review",
}

/**
 * The copies that didn't work out, one line per reason in the order they were tried ("anna, bob,
 * carl: offline"). The downloader's line drops its reason when the line under the status says it.
 */
export function groupTried(attempts: HuntAttempt[], said: string | null): Tried[] {
  const groups: Tried[] = []
  for (const attempt of attempts) {
    const name = attempt.external ?? (attempt.username || "Nobody")
    const plain = plainSaid(attempt.reason, { downloader: attempt.external, who: attempt.username })
    let why = plain?.why ?? lowerFirst(OUTCOME[attempt.outcome] ?? "")
    if (attempt.external && said && plain && plain.line.toLowerCase() === said.toLowerCase()) why = ""
    const group = groups.find((g) => g.why === why)
    if (group) {
      if (!group.names.includes(name)) group.names.push(name)
    } else {
      groups.push({ names: [name], why })
    }
  }
  return groups
}
