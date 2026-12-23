import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import type { Candidate, DownloadJob, JobFile } from "@/lib/api"
import { describeJob, fileReason, placeholderJob } from "@/lib/downloads"
import { repeatMessage } from "@/lib/hunts"
import { holdsAlbum, type LibraryMatch, libraryAlbumOf, ownership } from "@/lib/library"

// Simplicity parity with iOS #184, #185 and #187: each error once, in plain words; no confirm
// where a toast does; a copy of what the library has opens the library's album.

const file = (name: string, error: string | null = null): JobFile => ({
  path: name,
  name,
  size: 1,
  status: "failed",
  bytes: 0,
  place_in_queue: null,
  error,
})

function failed(files: JobFile[], error: string | null = null): DownloadJob {
  const job = placeholderJob({ username: "anna", folder: "@@music\\Mitski", title: "Be the Cowboy", parent: "Mitski", files: [] }, "sam")
  return { ...job, id: "j", status: "failed", files, error }
}

describe("a failed download says why once", () => {
  test("the header in plain words, files only when they differ", () => {
    const same = "gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall"
    const job = failed([file("01 a.flac", same), file("02 b.flac", same), file("03 c.flac", "anna declined: File not shared")])
    expect(describeJob(job)).toBe("anna is offline")
    expect(fileReason(job.files[0], job)).toBeNull()
    expect(fileReason(job.files[1], job)).toBeNull()
    expect(fileReason(job.files[2], job)).toBe("anna stopped sharing it")
  })

  test("the job's own error is the plain header", () => {
    const job = failed([file("01 a.flac")], "delune restarted before this finished. Fetch it again.")
    expect(describeJob(job)).toBe("Interrupted by a restart")
    expect(fileReason(job.files[0], job)).toBeNull()
  })
})

describe("a repeat download asks nothing", () => {
  test("the toast says what the library has", () => {
    expect(repeatMessage("FLAC 16/44.1")).toBe("In your library as FLAC 16/44.1")
    expect(repeatMessage(null)).toBe("In your library")
  })

  test("no Download anyway confirm, no copy count line", () => {
    const read = (path: string) => readFileSync(join(import.meta.dir, "..", path), "utf8")
    expect(read("components/release-modal.tsx")).not.toContain("Download anyway")
    expect(read("components/hunts-section.tsx")).not.toContain("didn't work out")
  })
})

const candidate = (names: string[]) =>
  ({
    id: "c",
    title: "Kid A",
    parent: "Radiohead",
    files: names.map((name) => ({ name, path: name, audio: true })),
  }) as unknown as Candidate
const holding = (titles: string[]): LibraryMatch => ({
  state: "in-library",
  album: "Kid A",
  artist: "Radiohead",
  year: 2000,
  tracks: titles.map((title, i) => ({ title, track: i + 1, disc: 1 })),
  quality_label: "FLAC 16/44.1",
  quality: null,
  navidrome_link: null,
})

describe("search rows mark what the library has", () => {
  const kidA = candidate(["01 Everything in Its Right Place.flac", "02 Kid A.flac"])

  test("every track, or none named alike, is the album", () => {
    expect(holdsAlbum(ownership(kidA, holding(["Everything in Its Right Place", "Kid A"])))).toBe(true)
    expect(holdsAlbum(ownership(kidA, holding(["Untitled"])))).toBe(true)
    expect(holdsAlbum(ownership(kidA, holding(["Kid A"])))).toBe(false)
    expect(holdsAlbum(ownership(kidA, { ...holding([]), state: "not-in-library" }))).toBe(false)
  })

  test("a copy of an owned album opens the library's album; one that adds tracks opens itself", () => {
    expect(libraryAlbumOf(kidA, holding(["Everything in Its Right Place", "Kid A"]))).toEqual({ artist: "Radiohead", title: "Kid A" })
    expect(libraryAlbumOf(kidA, holding(["Kid A"]))).toBeNull()
    expect(libraryAlbumOf(kidA, undefined)).toBeNull()
  })
})
