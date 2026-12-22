import type { Candidate, Quality, ResolvedLink } from "@/lib/api"

export type Tier = "hires" | "lossless" | "lossy" | "unknown"

export const TIERS: { id: Tier; label: string }[] = [
  { id: "hires", label: "Hi-res" },
  { id: "lossless", label: "Lossless" },
  { id: "lossy", label: "Lossy" },
]

const LOSSLESS = new Set(["flac", "alac", "wav", "aiff"])

export function tierOf(quality: Quality | null): Tier {
  if (!quality) return "unknown"
  if (!LOSSLESS.has(quality.codec)) return "lossy"
  if ((quality.bit_depth ?? 16) > 16 || (quality.sample_rate ?? 44_100) > 48_000) return "hires"
  return "lossless"
}

const RANK: Record<Tier, number> = { unknown: 0, lossy: 1, lossless: 2, hires: 3 }

/**
 * Whether a copy of `chosen` quality would only repeat the library's: its copy is the same tier
 * or better (lossy < lossless < hi-res). Unknown quality on either side is no upgrade.
 */
export function isRepeat(library: Quality | null | undefined, chosen: Quality | null): boolean {
  if (!library || !chosen) return true
  return RANK[tierOf(library)] >= RANK[tierOf(chosen)]
}

/** Tailwind classes for text and the row edge, per tier. */
export const TIER_TEXT: Record<Tier, string> = {
  hires: "text-q-hires",
  lossless: "text-q-lossless",
  lossy: "text-q-lossy",
  unknown: "text-q-unknown",
}

export const TIER_BG: Record<Tier, string> = {
  hires: "bg-q-hires",
  lossless: "bg-q-lossless",
  lossy: "bg-q-lossy",
  unknown: "bg-q-unknown",
}

/** A plain-language description, e.g. "24 bit, 96 kHz" or "320 kbps". */
export function describeQuality(quality: Quality | null): string {
  if (!quality) return "Quality not reported"
  const parts: string[] = []
  if (LOSSLESS.has(quality.codec)) {
    if (quality.bit_depth) parts.push(`${quality.bit_depth} bit`)
    if (quality.sample_rate) parts.push(`${formatKhz(quality.sample_rate)} kHz`)
    return parts.length ? parts.join(", ") : "Lossless"
  }
  if (quality.bitrate_kbps) parts.push(`${quality.bitrate_kbps} kbps`)
  if (quality.vbr) parts.push("variable")
  return parts.length ? parts.join(", ") : "Bitrate not reported"
}

function formatKhz(hz: number) {
  return hz % 1000 === 0 ? String(hz / 1000) : (hz / 1000).toFixed(1)
}

export type SortKey = "quality" | "speed" | "tracks"

type Compare = (a: Candidate, b: Candidate) => number

/** Median audio file count across results: what a full release looks like in this search. */
export function typicalTracks(results: Candidate[]): number {
  if (!results.length) return 1
  const counts = results.map((c) => c.audio_files).sort((a, b) => a - b)
  return Math.max(1, counts[Math.floor(counts.length / 2)])
}

/**
 * What a full copy of the release looks like: its tracklist's length when known
 * (`known`), else the search's median. Mirrors `FullRelease` in delune-core.
 */
export type FullRelease = { tracks: number; known: boolean }

/** How many tracks the album has, when the pasted link is an album with a tracklist. */
export function releaseTracks(link: ResolvedLink | null | undefined): number | null {
  return link?.kind === "album" && link.tracks.length > 0 ? link.tracks.length : null
}

export function fullRelease(results: Candidate[], link?: ResolvedLink | null): FullRelease {
  const tracks = releaseTracks(link)
  return tracks ? { tracks, known: true } : { tracks: typicalTracks(results), known: false }
}

/** Every track of a known tracklist (bonus tracks are fine), else about the median (60%). */
export function isComplete(c: Candidate, full: FullRelease) {
  const tracks = Math.max(1, full.tracks)
  const needed = full.known ? tracks : Math.min(tracks, Math.max(1, Math.floor((full.tracks * 6) / 10)))
  return c.audio_files >= needed
}

/** How many of a full release's tracks a folder has, capped so bonus tracks don't count. */
function coverage(c: Candidate, full: FullRelease) {
  return Math.min(c.audio_files, Math.max(1, full.tracks))
}

/**
 * Mirrors `Candidate::compare_with` in delune-core: full albums first, then the
 * highest quality. Complete folders over fragments, more of the release's tracks,
 * then `quality_rank` (hi-res, CD, lossy, unknown), consistency and availability.
 */
export function compareBest(full: FullRelease): Compare {
  return (a, b) =>
    Number(isComplete(b, full)) - Number(isComplete(a, full)) ||
    coverage(b, full) - coverage(a, full) ||
    b.quality_rank - a.quality_rank ||
    Number(a.mixed_quality) - Number(b.mixed_quality) ||
    Number(b.free_slot) - Number(a.free_slot) ||
    a.queue_length - b.queue_length ||
    b.avg_speed - a.avg_speed ||
    a.id.localeCompare(b.id)
}

export const SORTS: Record<SortKey, { label: string; compare: (full: FullRelease) => Compare }> = {
  quality: { label: "Best quality", compare: compareBest },
  speed: {
    label: "Fastest",
    compare: (full) => (a, b) =>
      Number(b.free_slot) - Number(a.free_slot) ||
      a.queue_length - b.queue_length ||
      b.avg_speed - a.avg_speed ||
      compareBest(full)(a, b),
  },
  tracks: { label: "Most tracks", compare: (full) => (a, b) => b.audio_files - a.audio_files || compareBest(full)(a, b) },
}
