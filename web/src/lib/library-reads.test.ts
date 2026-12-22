import { describe, expect, test } from "bun:test"

import { readLibraryHealth, readLibraryStorage, readLibraryTags } from "@/lib/library-reads"

describe("library panels read their answers tolerantly", () => {
  test("missing lists and fields come back empty, never a throw", () => {
    for (const raw of [null, [], "oops", {}, { findings: "x", trash: null, people: 3 }]) {
      const health = readLibraryHealth(raw)
      expect(health.findings).toEqual([])
      expect(health.trash).toEqual([])
      expect(health.checking).toBe(false)
      const tags = readLibraryTags(raw)
      expect(tags.findings).toEqual([])
      const storage = readLibraryStorage(raw)
      expect(storage.people).toEqual([])
      expect(storage.biggest).toEqual([])
      expect(storage.library_bytes).toBeNull()
    }
  })

  test("a tag finding without changes gets an empty list; good data passes through", () => {
    const tags = readLibraryTags({ albums: 3, findings: [{ id: "t1", album: "Untrue", artist: "Burial" }], checking: true })
    expect(tags.findings[0].changes).toEqual([])
    expect(tags.albums).toBe(3)
    expect(tags.checking).toBe(true)
    expect(readLibraryStorage({ library_bytes: 5, people: [{ username: "a", bytes: 5 }] }).people).toHaveLength(1)
  })
})
