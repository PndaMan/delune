import { useQuery } from "@tanstack/react-query"
import { useContext } from "react"

import type { CoverStatus } from "@/components/cover"
import type { Candidate, DownloadJob, Quality } from "@/lib/api"
import { SearchContext } from "@/lib/artwork"
import {
  bearsOn,
  exactly,
  type FileForms,
  fileForms,
  formsMatch,
  sceneGroup,
  songForms,
  spelledName,
  spellings,
  withoutGroup,
} from "@/lib/track-name"

export type LibraryTrack = { title: string; track: number | null; disc: number | null; duration_secs: number | null }
export type LibraryMatch = {
  state: "unknown" | "not-in-library" | "in-library"
  album: string | null
  artist: string | null
  year: number | null
  tracks: LibraryTrack[]
  quality_label: string | null
  quality: Quality | null
  /** The album's page in Navidrome's web app, where it plays. */
  navidrome_link: string | null
}

/** The cache key for one library lookup, so a tap can read the row's last answer without asking. */
export const libraryKey = (artist: string | null | undefined, album: string | null | undefined, context: string | null) =>
  ["library", artist ?? "", album ?? "", context ?? ""] as const

/**
 * What your Navidrome library already holds of this release. Cached briefly, like the server.
 * A Soulseek copy matches with the search as context; a catalogue album passes `null`.
 */
export function useLibraryAlbum(artist: string | null, album: string | null, catalogue = false) {
  const searched = useContext(SearchContext)
  const context = catalogue ? null : searched
  return useQuery({
    queryKey: libraryKey(artist, album, context),
    enabled: !!album,
    staleTime: 60_000,
    retry: false,
    queryFn: async ({ signal }): Promise<LibraryMatch> => {
      const params = new URLSearchParams({ album: album ?? "" })
      if (artist) params.set("artist", artist)
      if (context) params.set("context", context)
      const res = await fetch(`/api/v1/library/album?${params}`, { signal })
      if (!res.ok) throw new Error(`library lookup failed: ${res.status}`)
      return res.json() as Promise<LibraryMatch>
    },
  })
}

export type Ownership = {
  /** Every audio file in this folder has a counterpart in the library. */
  complete: boolean
  /** Audio file names (not paths) the library doesn't have yet. */
  missing: Set<string>
  owned: number
}

/**
 * Compare a shared folder with the library copy, track by track: a file counts as
 * owned when its title matches a library track's. Returns null when the album
 * isn't in the library at all.
 */
export function ownership(candidate: Candidate, library: LibraryMatch | undefined): Ownership | null {
  if (!library || library.state !== "in-library") return null
  // A re-render (each downloads poll) asks again with the same folder and library answer.
  const seen = owned.get(candidate)
  if (seen?.library === library) return seen.result
  const result = ownershipNow(candidate, library)
  owned.set(candidate, { library, result })
  return result
}
const owned = new WeakMap<Candidate, { library: LibraryMatch; result: Ownership }>()

function ownershipNow(candidate: Candidate, library: LibraryMatch): Ownership {
  const context = [library.artist, library.album]
  const audio = candidate.files.filter((f) => f.audio)
  const { held } = claim(
    audio.map((f) => f.name),
    library.tracks.map((t) => t.title),
    () => context,
  )
  const missing = new Set(audio.filter((_, f) => !held[f]).map((f) => f.name))
  const owned = held.filter(Boolean).length
  return { complete: missing.size === 0, missing, owned }
}

/**
 * Which files are which songs, one to one: each song stands for one file, so an album with
 * "Intro" once doesn't own both discs' intros. The closest match wins, whichever file comes
 * first: every exact match is made before any tolerant one, so "01 Rain" can't take the "Harbor
 * Rain" that "05 Harbor Rain" is. A scene group is the field every file ends in
 * ("01-velvet_harbor-glass_hours-grp"). `contextOf`: the artist, then the album, of song `i`.
 */
export function claim(
  files: readonly string[],
  songs: readonly string[],
  contextOf: (song: number) => readonly (string | null | undefined)[],
): { held: boolean[]; used: boolean[] } {
  const group = sceneGroup(files)
  const named = files.map((name) => (group ? withoutGroup(name, group) : name))
  // Each song is read once, and each file once for every context that bears on its name: an
  // artist the name doesn't hold reads as unknown, so a compilation's per-track artists don't
  // make a file read again for every track. Exact keys go first, so the tolerant match only runs
  // on what's left.
  const contexts = songs.map((_, i) => contextOf(i))
  const forms = songs.map((title, i) => songForms(title, contexts[i].slice(0, 1)))
  // Songs that share a context (all of them, but on a compilation) share each file's reading.
  const ids = new Map<string, number>()
  const contextId = contexts.map((c) => {
    const key = c.map((x) => x ?? "").join("\u0001")
    if (!ids.has(key)) ids.set(key, ids.size)
    return ids.get(key) ?? 0
  })
  const spelt = new Map<string, string[]>()
  const spell = (c: string) => {
    let known = spelt.get(c)
    if (!known) spelt.set(c, (known = spellings(c)))
    return known
  }
  const names = named.map(spelledName)
  const readings = named.map(() => new Map<string, FileForms>())
  const read: (FileForms | undefined)[] = []
  const fileOf = (f: number, i: number) => {
    const at = f * ids.size + contextId[i]
    let file = read[at]
    if (!file) {
      const context = contexts[i].map((c) => (c && bearsOn(names[f], spell(c)) ? c : null))
      const key = context.map((c) => c ?? "").join("\u0001")
      file = readings[f].get(key)
      if (!file) readings[f].set(key, (file = fileForms(named[f], context)))
      read[at] = file
    }
    return file
  }
  const tiers: (number | undefined)[] = []
  const tierOf = (f: number, i: number) => (tiers[f * songs.length + i] ??= formsMatch(fileOf(f, i), forms[i]))
  const used = songs.map(() => false)
  const held = files.map(() => false)
  for (const tier of [1, 2, 3]) {
    files.forEach((_, f) => {
      if (held[f]) return
      const at = songs.findIndex((_, i) => !used[i] && (tier === 1 ? exactly(fileOf(f, i), forms[i]) : tierOf(f, i) === tier))
      if (at >= 0) [used[at], held[f]] = [true, true]
    })
  }
  return { held, used }
}

/**
 * The library has the album this copy is: every track, or the album with none of its songs named
 * alike (files named "Track 01", say), which is still the album (iOS LibraryCopy.state).
 */
export const holdsAlbum = (owned: Ownership | null): boolean => !!owned && (owned.complete || owned.owned === 0)

/**
 * The library's album a copy only repeats, to open in place of the copy (Apple Music opens your
 * copy of what you have). Null when the copy would add something.
 */
export function libraryAlbumOf(
  candidate: Candidate,
  library: LibraryMatch | undefined,
): { artist: string; title: string } | null {
  if (!holdsAlbum(ownership(candidate, library)) || !library?.album || !library.artist) return null
  return { artist: library.artist, title: library.album }
}

/** Which overlay a cover gets: an active download wins over what the library holds. */
export function coverStatus(job: DownloadJob | undefined, owned: Ownership | null): CoverStatus | undefined {
  if (job && (job.status === "queued" || job.status === "downloading")) {
    return { kind: "downloading", progress: job.total_bytes ? job.bytes / job.total_bytes : 0 }
  }
  if (job?.status === "imported" || holdsAlbum(owned)) return { kind: "in-library" }
  if (owned && owned.owned > 0) return { kind: "in-library", partial: true }
  return undefined
}
