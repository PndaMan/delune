import { createContext, useContext, useEffect, useSyncExternalStore } from "react"

import type { Candidate, CandidateFile, ResolvedLink } from "@/lib/api"
import { claim } from "@/lib/library"

/** The link the current search came from, if it did. */
export const ResolvedContext = createContext<ResolvedLink | null>(null)
export const useResolved = () => useContext(ResolvedContext)

export type LinkMatch =
  /** How much of the linked album's tracklist this folder holds. */
  | { kind: "album"; matched: number; total: number }
  /** The linked track's file in this folder, if it has one. */
  | { kind: "track"; file: CandidateFile | undefined }

// `at`: the list's sort when this was worked out (see [`rankByLink`]).
const cache = new WeakMap<Candidate, { link: ResolvedLink; match: LinkMatch | null; at: number }>()
let rankVersion = 0

/**
 * Compare a shared folder with what a link points at. Null when there's nothing to
 * compare against: no link, or a service that doesn't list tracks.
 */
export function matchLink(candidate: Candidate, link: ResolvedLink | null): LinkMatch | null {
  if (!link) return null
  const hit = cache.get(candidate)
  if (hit?.link === link) return hit.match

  // The same match ownership uses, knowing the link's artist and album: "01 - Velvet Harbor -
  // Glass Hours.flac" is "Glass Hours".
  const files = candidate.files.filter((f) => f.audio)
  const names = files.map((f) => f.name)
  let match: LinkMatch | null = null
  if (link.kind === "track") {
    const { held } = claim(names, [link.title], () => [link.artist, link.album])
    match = { kind: "track", file: files.find((_, f) => held[f]) }
  } else if (link.kind === "album" && link.tracks.length > 0) {
    const { used } = claim(
      names,
      link.tracks.map((t) => t.title),
      (i) => [link.tracks[i].artist ?? link.artist, link.album ?? link.title],
    )
    match = { kind: "album", matched: used.filter(Boolean).length, total: link.tracks.length }
  }
  cache.set(candidate, { link, match, at: rankVersion })
  return match
}

/** 0 is the closest match. Sorting by this first puts the linked release at the top. */
export function relevance(match: LinkMatch | null): number {
  if (!match) return 0
  if (match.kind === "track") return match.file ? 0 : 1
  const ratio = match.matched / Math.max(1, match.total)
  return ratio >= 0.9 ? 0 : ratio >= 0.5 ? 1 : 2
}

/** The match already worked out for this folder and link; undefined while it's still to come. */
export function peekLink(candidate: Candidate, link: ResolvedLink | null): LinkMatch | null | undefined {
  if (!link) return null
  const hit = cache.get(candidate)
  return hit?.link === link ? hit.match : undefined
}

// Folders still to compare, worked through between frames so a search's list never waits on
// them: one folder at a time, a few milliseconds a turn, then the page gets the turn back. Only
// the latest link's: a newly pasted one drops what was left of the last.
const queue: Candidate[] = []
const queued = new Set<Candidate>()
let current: ResolvedLink | null = null
const listeners = new Set<() => void>()
const rankListeners = new Set<() => void>()
let version = 0
let rankedAt = 0
let timer: ReturnType<typeof setTimeout> | null = null
const TURN_MS = 8
// The list re-sorts when a run of comparisons is done, and at most this often while one goes on,
// so it moves once or twice instead of once a turn. Rows show their own match as soon as it's known.
const RANK_MS = 250

function work() {
  timer = null
  const start = performance.now()
  while (queue.length && performance.now() - start < TURN_MS) {
    const next = queue.shift()
    if (!next) break
    queued.delete(next)
    if (current) matchLink(next, current)
  }
  version++
  for (const listener of listeners) listener()
  const now = performance.now()
  if (!queue.length || now - rankedAt >= RANK_MS) {
    rankedAt = now
    rankVersion++
    for (const listener of rankListeners) listener()
  }
  if (queue.length) timer = setTimeout(work, 0)
}

/** Compare these folders with the link soon, in turns (see [`peekLink`] and [`useLinkVersion`]). */
export function scheduleLinks(candidates: readonly Candidate[], link: ResolvedLink | null) {
  if (!link) return
  if (link !== current) {
    current = link
    queue.length = 0
    queued.clear()
  }
  const idle = queue.length === 0
  for (const candidate of candidates)
    if (!queued.has(candidate) && peekLink(candidate, link) === undefined) {
      queued.add(candidate)
      queue.push(candidate)
    }
  if (idle && queue.length) rankedAt = performance.now()
  if (queue.length && timer === null) timer = setTimeout(work, 0)
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => listeners.delete(listener)
}
/** Bumps each turn of [`scheduleLinks`], so a row can show its match once it's known. */
export const useLinkVersion = () => useSyncExternalStore(subscribe, () => version, () => version)

/** Called whenever the list should sort again by what's known so far. */
export const subscribeRanks = (listener: () => void) => {
  rankListeners.add(listener)
  return () => rankListeners.delete(listener)
}
/** Bumps when the list should sort again: see [`RANK_MS`]. */
export const useRankVersion = () => useSyncExternalStore(subscribeRanks, () => rankVersion, () => rankVersion)

/** This folder's match with the current link: undefined while it's still to compare. */
export function useLinkMatch(candidate: Candidate): LinkMatch | null | undefined {
  const link = useResolved()
  useLinkVersion()
  const match = peekLink(candidate, link)
  useEffect(() => {
    if (match === undefined) scheduleLinks([candidate], link)
  }, [candidate, link, match])
  return match
}

/** [`relevance`], with a folder still to compare after every compared one. */
export const pendingRelevance = (match: LinkMatch | null | undefined) => (match === undefined ? 3 : relevance(match))

/** The match as the list last sorted by it: one worked out since waits for the next sort. */
function rankedLink(candidate: Candidate, link: ResolvedLink | null): LinkMatch | null | undefined {
  if (!link) return null
  const hit = cache.get(candidate)
  if (hit?.link !== link) return undefined
  return hit.at < rankVersion || !queue.length ? hit.match : undefined
}

/**
 * The list as shown: folders that match the pasted link first, whatever the sort, and those still
 * to compare after them all, as they arrived, so none reaches the top rows before it's compared.
 * A search's new folders landing re-sort it by what the last sort knew, so folders already on
 * screen move only when [`useRankVersion`] bumps.
 */
export function rankByLink(folders: Candidate[], link: ResolvedLink | null, compare: (a: Candidate, b: Candidate) => number) {
  const PENDING = pendingRelevance(undefined)
  const rank = new Map(folders.map((c, i) => [c, { rank: pendingRelevance(rankedLink(c, link)), arrived: i }]))
  return folders.sort((a, b) => {
    const x = rank.get(a)
    const y = rank.get(b)
    if (!x || !y) return 0
    if (x.rank === PENDING && y.rank === PENDING) return x.arrived - y.arrived
    return x.rank - y.rank || compare(a, b)
  })
}
