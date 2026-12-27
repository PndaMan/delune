import { useQuery } from "@tanstack/react-query"
import { useContext } from "react"

import type { CoverStatus } from "@/components/cover"
import type { Candidate, DownloadJob, Quality } from "@/lib/api"
import { SearchContext } from "@/lib/artwork"
import { fileTitles, libraryTitleKey, sameTitle, titleKey } from "@/lib/track-name"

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
  // Each library song stands for one file: an album with "Intro" once doesn't own both discs' intros.
  const context = [library.artist, library.album]
  const titles: (string | null)[] = library.tracks.map((t) => libraryTitleKey(t.title, [library.artist])).filter(Boolean)

  const missing = new Set<string>()
  let owned = 0
  for (const file of candidate.files) {
    if (!file.audio) continue
    // Best guess first: "01 - Other Guy - Title" is "Title" when the library has no "Other Guy - Title".
    let at = -1
    for (const guess of fileTitles(file.name, context)) {
      const key = titleKey(guess)
      at = titles.findIndex((t) => t !== null && sameTitle(key, t))
      if (at >= 0) break
    }
    if (at >= 0) {
      titles[at] = null
      owned++
    } else missing.add(file.name)
  }
  return { complete: missing.size === 0, missing, owned }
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
