import Foundation
import Testing

@testable import Delune

// MARK: - Raw server and transfer text in plain words (simplicity audit §2)

@Suite struct PlainReasonTests {
    private func line(_ raw: String, downloader: String? = nil, who: String? = nil) -> String? {
        PlainReason.line(raw, downloader: downloader, who: who)
    }

    @Test func soulseekTransfersSayWhoAndWhy() {
        #expect(line("gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall") == "anna is offline")
        #expect(line("Gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall.") == "anna is offline",
                "hunts.rs capitalises it and may end it with a stop")
        #expect(line("gave up after 3 tries: bob didn't answer in time") == "bob didn't answer")
        #expect(line("gave up after 2 tries: carl accepted but never started sending") == "carl never started sending")
        #expect(line("gave up after 5 tries: the transfer from dave dropped (connection reset)") == "dave's connection dropped")
        #expect(line("gave up after 5 tries: erin's upload failed") == "erin couldn't send it")
        #expect(line("gave up after 5 tries: the connection to finn closed") == "finn hung up")
        #expect(line("gina declined: File not shared") == "gina stopped sharing it")
        #expect(line("hal declined: Too many megabytes") == "hal's queue is full")
        #expect(line("hal declined: Queue full") == "hal's queue is full")
        #expect(line("ivy declined: Banned") == "ivy doesn't share with you")
        #expect(line("there's no Soulseek user called jo") == "jo is gone")
        #expect(line("not connected to Soulseek") == "Soulseek isn't connected")
        #expect(line("couldn't save the file: Permission denied (os error 13)") == "Couldn't save to your music folder")
    }

    @Test func aCapitalisedNameKeepsTheUsersOwnCase() {
        #expect(line("Anna declined: File not shared", who: "anna") == "anna stopped sharing it")
        #expect(PlainReason.said("gave up after 5 tries: couldn't connect to anna; they may be offline or behind a firewall")
            == PlainReason.Said(who: "anna", why: "offline", line: "anna is offline"))
    }

    @Test func huntsAndDownloads() {
        #expect(line("the download was abandoned") == "Stopped")
        #expect(line("Stopped.") == "Stopped")
        #expect(line("Stopped from Downloads.") == "Stopped")
        #expect(line("Nothing arrived for half an hour.") == "Stalled for 30 minutes")
        #expect(line("It was removed from Downloads.") == "Removed from Downloads")
        #expect(line("A file couldn't be downloaded.") == "A track failed")
        #expect(line("delune restarted before this finished. Fetch it again.") == "Interrupted by a restart")
        #expect(line("Its album hunt is on it.") == "Already being fetched")
        #expect(line("Nobody is sharing it yet") == "Nobody is sharing it yet", "already plain")
        #expect(line("Track 9 is cut short") == "Track 9 is cut short")
    }

    @Test func whatTheScreenShowsAlreadySaysNothing() {
        #expect(line("5 copies didn't work out") == nil)
        #expect(line("It's already downloading, or found a copy.") == nil)
        #expect(line("It's already being handed over.") == nil)
        #expect(line("No downloader is set up.") == nil)
        #expect(line("That download isn't running.") == nil)
        #expect(line("") == nil)
        #expect(PlainReason.line(nil) == nil)
    }

    @Test func theDownloadersMisses() {
        #expect(line("spotiflac: No results", downloader: "spotiflac") == "spotiflac couldn't find it")
        #expect(line("SpotiFLAC: Track not available", downloader: "SpotiFLAC") == "SpotiFLAC couldn't find it")
        #expect(line("Not found with SpotiFLAC") == "SpotiFLAC couldn't find it")
        #expect(line("SpotiFLAC finished (exit 0) but left no files.") == "SpotiFLAC couldn't find it")
        #expect(line("The command didn't leave any music behind.", downloader: "yt-dlp") == "yt-dlp couldn't find it")
        #expect(line("SpotiFLAC stopped (exit 1). Last line: No results for this track") == "SpotiFLAC couldn't find it")
        #expect(line("SpotiFLAC stopped (exit 2). Last line: rate limited by Deezer") == "SpotiFLAC failed: rate limited by Deezer")
        #expect(line("SpotiFLAC stopped (exit 2).") == "SpotiFLAC failed")
        #expect(line("spotty: login expired", downloader: "spotty") == "spotty failed: login expired")
        #expect(line("It isn't on Deezer, so there's nothing to hand over.") == "Not on Deezer")
    }

    @Test func aTimingOrProgressLineIsNeverTheReason() {
        #expect(line("SpotiFLAC: Elapsed time for this download loop: 5s", downloader: "SpotiFLAC") == "SpotiFLAC didn't get anything")
        #expect(line("SpotiFLAC didn't get anything.", downloader: "SpotiFLAC") == "SpotiFLAC didn't get anything")
        #expect(PlainReason.said("SpotiFLAC didn't get anything.", downloader: "SpotiFLAC")?.who == "SpotiFLAC")
        #expect(line("SpotiFLAC stopped (exit 1). Last line: Elapsed time for this download loop: 5s") == "SpotiFLAC failed")
        #expect(line("SpotiFLAC finished (exit 0) but left no files. Last line: Done") == "SpotiFLAC didn't get anything")
        #expect(line("SpotiFLAC: Error: no stream for this track", downloader: "SpotiFLAC") == "SpotiFLAC failed: Error: no stream for this track",
                "the server picks an earlier real error over a later timing line")
        #expect(line("tool stopped (exit 3). Last line: denied: https://h.example.com/…") == "tool failed: denied: https://h.example.com/…",
                "the server hides secrets before the line reaches the apps")
    }

    @Test func theLinesThatSayWhy() {
        for noise in ["Elapsed time for this download loop: 5s", "42%", " 37.5% of 9.81MiB at 1.2MiB/s ETA 00:04", "Downloading 3/12",
                      "Done", "Done.", "Finished", "Total: 0 failed", "Total time: 12.3s", "Errors: 0", "3.4 MB/s", "12", "3/12",
                      "--------", "=====", "Searching Tidal", "HTTP/1.1 200 OK", "Traceback (most recent call last):"] {
            #expect(!PlainReason.saysWhy(noise), "\(noise)")
        }
        for error in ["Error: track not found", "Failed to download: HTTP 403", "HTTP/1.1 404", "Response 503 from the server",
                      "Status code: 429", "Unable to log in", "Access denied", "Invalid URL", "Unsupported link", "Connection refused",
                      "403 Forbidden", "requests.exceptions.HTTPError: 500 Server Error", "KeyError: 'id'", "Rate limited",
                      "Downloading failed: no stream"] {
            #expect(PlainReason.saysWhy(error), "\(error)")
        }
    }

    @Test func theAppsOwnErrorWords() {
        #expect(line("You don't have permission for that.") == "Not allowed")
        #expect(line("That isn't there any more.") == "Gone")
        #expect(line("Your server is busy. Try again in a moment.") == "Server's busy")
        #expect(line("Something went wrong on your server.") == "Something went wrong")
        #expect(line("That didn't work. Try again.") == "Something went wrong")
    }

    @Test func theServersPlainLineWins() {
        #expect(PlainReason.line("SpotiFLAC stopped (exit 2). Last line: x", plain: "SpotiFLAC couldn't sign in") == "SpotiFLAC couldn't sign in")
        #expect(PlainReason.line("Not found with SpotiFLAC", plain: "  ") == "SpotiFLAC couldn't find it", "a blank plain line is no line")
    }

    @Test func anythingElseIsOneLine() {
        #expect(line("First line\nsecond line") == "First line")
        #expect(line(String(repeating: "a", count: 300))?.count == 120)
    }

    @Test func aPlainLineStaysTheSame() {
        for plain in ["anna is offline", "SpotiFLAC couldn't find it", "SpotiFLAC failed: rate limited", "hal's queue is full",
                      "Stalled for 30 minutes", "Not on Deezer", "Soulseek isn't connected", "Stopped"] {
            #expect(line(plain) == plain)
        }
    }
}
