import { describe, expect, test } from "bun:test"

import { plainLine, plainSaid, saysWhy } from "@/lib/plain-reason"

// The same cases as iOS PlainReasonTests.swift.
const line = (raw: string, downloader?: string, who?: string) => plainLine(raw, { downloader, who })

describe("raw server and transfer text in plain words", () => {
  test("Soulseek transfers say who and why", () => {
    expect(line("gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall")).toBe("anna is offline")
    // hunts.rs capitalises it and may end it with a stop
    expect(line("Gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall.")).toBe("anna is offline")
    expect(line("gave up after 3 tries: bob didn't answer in time")).toBe("bob didn't answer")
    expect(line("gave up after 2 tries: carl accepted but never started sending")).toBe("carl never started sending")
    expect(line("gave up after 5 tries: the transfer from dave dropped (connection reset)")).toBe("dave's connection dropped")
    expect(line("gave up after 5 tries: erin's upload failed")).toBe("erin couldn't send it")
    expect(line("gave up after 5 tries: the connection to finn closed")).toBe("finn hung up")
    expect(line("gina declined: File not shared")).toBe("gina stopped sharing it")
    expect(line("hal declined: Too many megabytes")).toBe("hal's queue is full")
    expect(line("hal declined: Queue full")).toBe("hal's queue is full")
    expect(line("ivy declined: Banned")).toBe("ivy doesn't share with you")
    expect(line("there's no Soulseek user called jo")).toBe("jo is gone")
    expect(line("not connected to Soulseek")).toBe("Soulseek isn't connected")
    expect(line("couldn't save the file: Permission denied (os error 13)")).toBe("Couldn't save to your music folder")
  })

  test("a capitalised name keeps the user's own case", () => {
    expect(line("Anna declined: File not shared", undefined, "anna")).toBe("anna stopped sharing it")
    expect(plainSaid("gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall")).toEqual({
      who: "anna",
      why: "offline",
      line: "anna is offline",
    })
  })

  test("hunts and downloads", () => {
    expect(line("the download was abandoned")).toBe("Stopped")
    expect(line("Stopped.")).toBe("Stopped")
    expect(line("Stopped from Downloads.")).toBe("Stopped")
    expect(line("Nothing arrived for half an hour.")).toBe("Stalled for 30 minutes")
    expect(line("It was removed from Downloads.")).toBe("Removed from Downloads")
    expect(line("A file couldn't be downloaded.")).toBe("A track failed")
    expect(line("delune restarted before this finished. Fetch it again.")).toBe("Interrupted by a restart")
    expect(line("Its album hunt is on it.")).toBe("Already being fetched")
    expect(line("Nobody is sharing it yet")).toBe("Nobody is sharing it yet")
    expect(line("Track 9 is cut short")).toBe("Track 9 is cut short")
  })

  test("what the screen shows already says nothing", () => {
    expect(line("5 copies didn't work out")).toBeNull()
    expect(line("It's already downloading, or found a copy.")).toBeNull()
    expect(line("It's already being handed over.")).toBeNull()
    expect(line("No downloader is set up.")).toBeNull()
    expect(line("That download isn't running.")).toBeNull()
    expect(line("")).toBeNull()
    expect(plainLine(null)).toBeNull()
  })

  test("the downloader's misses", () => {
    expect(line("spotiflac: No results", "spotiflac")).toBe("spotiflac couldn't find it")
    expect(line("SpotiFLAC: Track not available", "SpotiFLAC")).toBe("SpotiFLAC couldn't find it")
    expect(line("Not found with SpotiFLAC")).toBe("SpotiFLAC couldn't find it")
    expect(line("SpotiFLAC finished (exit 0) but left no files.")).toBe("SpotiFLAC couldn't find it")
    expect(line("The command didn't leave any music behind.", "yt-dlp")).toBe("yt-dlp couldn't find it")
    expect(line("SpotiFLAC stopped (exit 1). Last line: No results for this track")).toBe("SpotiFLAC couldn't find it")
    expect(line("SpotiFLAC stopped (exit 2). Last line: rate limited by Deezer")).toBe("SpotiFLAC failed: rate limited by Deezer")
    expect(line("SpotiFLAC stopped (exit 2).")).toBe("SpotiFLAC failed")
    expect(line("spotty: login expired", "spotty")).toBe("spotty failed: login expired")
    expect(line("It isn't on Deezer, so there's nothing to hand over.")).toBe("Not on Deezer")
  })

  test("a timing or progress line is never the reason", () => {
    expect(line("SpotiFLAC: Elapsed time for this download loop: 5s", "SpotiFLAC")).toBe("SpotiFLAC didn't get anything")
    expect(line("SpotiFLAC didn't get anything.", "SpotiFLAC")).toBe("SpotiFLAC didn't get anything")
    expect(plainSaid("SpotiFLAC didn't get anything.", { downloader: "SpotiFLAC" })?.who).toBe("SpotiFLAC")
    expect(line("SpotiFLAC stopped (exit 1). Last line: Elapsed time for this download loop: 5s")).toBe("SpotiFLAC failed")
    expect(line("SpotiFLAC finished (exit 0) but left no files. Last line: Done")).toBe("SpotiFLAC didn't get anything")
    // The server picks an earlier real error over a later timing line, and the apps show it.
    expect(line("SpotiFLAC: Error: no stream for this track", "SpotiFLAC")).toBe("SpotiFLAC failed: Error: no stream for this track")
    // The server hides secrets before the line reaches the apps.
    expect(line("tool stopped (exit 3). Last line: denied: https://h.example.com/…")).toBe("tool failed: denied: https://h.example.com/…")
  })

  test("the lines that say why (the same table as external.rs says_why)", () => {
    for (const noise of [
      "Elapsed time for this download loop: 5s",
      "42%",
      " 37.5% of 9.81MiB at 1.2MiB/s ETA 00:04",
      "Downloading 3/12",
      "Done",
      "Done.",
      "Finished",
      "Total: 0 failed",
      "Total time: 12.3s",
      "Errors: 0",
      "3.4 MB/s",
      "12",
      "3/12",
      "--------",
      "=====",
      "Searching Tidal",
      "HTTP/1.1 200 OK",
      "Traceback (most recent call last):",
    ])
      expect([noise, saysWhy(noise)]).toEqual([noise, false])
    for (const error of [
      "Error: track not found",
      "Failed to download: HTTP 403",
      "HTTP/1.1 404",
      "Response 503 from the server",
      "Status code: 429",
      "Unable to log in",
      "Access denied",
      "Invalid URL",
      "Unsupported link",
      "Connection refused",
      "403 Forbidden",
      "requests.exceptions.HTTPError: 500 Server Error",
      "KeyError: 'id'",
      "Rate limited",
      "Downloading failed: no stream",
    ])
      expect([error, saysWhy(error)]).toEqual([error, true])
  })

  test("the server's plain miss (#186) reads as it was sent", () => {
    expect(line("SpotiFLAC couldn't find this album.", "SpotiFLAC")).toBe("SpotiFLAC couldn't find this album")
    expect(line("SpotiFLAC: No tracks found to download.", "SpotiFLAC")).toBe("SpotiFLAC couldn't find it")
  })

  test("the app's own error words", () => {
    expect(line("You don't have permission for that.")).toBe("Not allowed")
    expect(line("That isn't there any more.")).toBe("Gone")
    expect(line("Your server is busy. Try again in a moment.")).toBe("Server's busy")
    expect(line("Something went wrong on your server.")).toBe("Something went wrong")
    expect(line("That didn't work. Try again.")).toBe("Something went wrong")
  })

  test("the server's plain line wins", () => {
    expect(plainLine("SpotiFLAC stopped (exit 2). Last line: x", { plain: "SpotiFLAC couldn't sign in" })).toBe(
      "SpotiFLAC couldn't sign in",
    )
    // a blank plain line is no line
    expect(plainLine("Not found with SpotiFLAC", { plain: "  " })).toBe("SpotiFLAC couldn't find it")
  })

  test("anything else is one line", () => {
    expect(line("First line\nsecond line")).toBe("First line")
    expect(line("a".repeat(300))?.length).toBe(120)
  })

  test("a plain line stays the same", () => {
    for (const plain of [
      "anna is offline",
      "SpotiFLAC couldn't find it",
      "SpotiFLAC failed: rate limited",
      "hal's queue is full",
      "Stalled for 30 minutes",
      "Not on Deezer",
      "Soulseek isn't connected",
      "Stopped",
    ]) {
      expect(line(plain)).toBe(plain)
    }
  })
})
