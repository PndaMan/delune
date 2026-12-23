import { describe, expect, test } from "bun:test"

import type { Pick, RadarRelease } from "@/lib/api.generated"
import { newReleases } from "@/lib/new-releases"

const pick = (id: string, artist: string, album: string) => ({ id, artist, album }) as unknown as Pick
const release = (id: number, artist: string, title: string, upcoming = false, owned = false) =>
  ({ id, artist, title, upcoming, in_library: owned }) as unknown as RadarRelease

// The same case as iOS ExploreFlowTests.newReleasesAreOneRowWithoutRepeats.
describe("New releases", () => {
  test("one row: picks, then the radar's own, out now before upcoming, never twice, never owned", () => {
    const picks = [pick("release:1", "Burial", "Dreamfear"), pick("release:2", "Mitski", "The Land")]
    const radar = [
      release(10, "Four Tet", "Three Drums", true),
      release(11, "BURIAL", "dreamfear"),
      release(12, "Mitskí", "The  Land"),
      release(13, "Big Thief", "Double Infinity"),
      release(14, "Bon Iver", "SABLE, fABLE", false, true),
    ]
    expect(newReleases(picks, radar).map((r) => r.id)).toEqual(["pick-release:1", "pick-release:2", "radar-13", "radar-10"])
    expect(newReleases(picks, radar, 3)).toHaveLength(3)
    expect(newReleases([], [])).toEqual([])
  })
})
