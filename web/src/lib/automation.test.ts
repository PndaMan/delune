import { describe, expect, test } from "bun:test"

import { artistKey, type Follow, followOf } from "@/lib/automation"

const follow = (artist: string): Follow => ({
  artist,
  deezer_id: 1,
  picture: null,
  added_by: "sam",
  since: 0,
  last_checked: null,
  seen: [],
})

describe("followOf", () => {
  test("finds the follow however Deezer spelled the name", () => {
    const follows = [follow("Beyoncé"), follow("AC/DC")]
    expect(followOf(follows, "beyonce")?.artist).toBe("Beyoncé")
    expect(followOf(follows, "ACDC")?.artist).toBe("AC/DC")
    expect(followOf(follows, "Daft Punk")).toBeUndefined()
  })

  test("a name with no letters or digits matches nothing", () => {
    expect(artistKey("!!!")).toBe("")
    expect(followOf([follow("???")], "!!!")).toBeUndefined()
  })
})
