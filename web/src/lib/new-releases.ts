import type { Pick, RadarRelease } from "@/lib/api.generated"

/** One card in "New releases": an Explore pick, or a followed artist's release from the radar. */
export type NewRelease = { kind: "pick"; id: string; pick: Pick } | { kind: "radar"; id: string; release: RadarRelease }

/** The same album however it's written: case, accents and spacing aside (iOS ExploreModel.releaseKey). */
export function releaseKey(artist: string, album: string): string {
  const fold = (text: string) =>
    text
      .normalize("NFD")
      .replace(/\p{M}/gu, "")
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean)
      .join(" ")
  return `${fold(artist)}\u001f${fold(album)}`
}

/**
 * One "New releases" row (iOS #179): Explore's out-now picks first, then the followed artists'
 * releases Explore didn't already have, out now before upcoming. Never one twice, never one the
 * library has.
 */
export function newReleases(picks: Pick[], radar: RadarRelease[], limit = 15): NewRelease[] {
  const seen = new Set<string>()
  const out: NewRelease[] = []
  const fresh = (key: string) => !seen.has(key) && !!seen.add(key)
  for (const pick of picks) if (fresh(releaseKey(pick.artist, pick.album))) out.push({ kind: "pick", id: `pick-${pick.id}`, pick })
  const unowned = radar.filter((r) => !r.in_library)
  for (const release of [...unowned.filter((r) => !r.upcoming), ...unowned.filter((r) => r.upcoming)])
    if (fresh(releaseKey(release.artist, release.title))) out.push({ kind: "radar", id: `radar-${release.id}`, release })
  return out.slice(0, limit)
}
