import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"

import type { Candidate, ResolvedLink } from "@/lib/api"
import { type LibraryMatch, ownership } from "@/lib/library"
import { MAINS_MISTAKES } from "@/lib/mains-mistakes"
import * as main from "@/lib/track-name.main"
import { fullRelease, SORTS } from "@/lib/quality"
import { matchLink, peekLink, pendingRelevance, rankByLink, scheduleLinks, subscribeRanks } from "@/lib/tracklist"
import { fileMatch, remembered } from "@/lib/track-name"

// A pasted link against a shared folder, by the shared fixtures (fixtures/matching): the same
// match ownership uses, knowing the link's artist and album.
type TrackCase = { id: string; library: string; file: string; owned: boolean; artist?: string; album?: string }
type FolderCase = { id: string; library: string[]; files: string[]; missing: string[] }
type Pair = [file: string, library: string, owned: 0 | 1, main: 0 | 1, reason: string]
const read = (name: string) => JSON.parse(readFileSync(join(import.meta.dir, `../../../fixtures/matching/${name}`), "utf8"))
const table = read("tracks.json") as { artist: string; album: string; cases: TrackCase[]; folders: FolderCase[] }
const oracle = read("oracle.json") as { artist: string; album: string; pairs: Pair[] }

const folder = (files: string[]) =>
  ({ files: files.map((name) => ({ name, audio: !name.endsWith(".jpg"), size: 1 })) }) as unknown as Candidate
const link = (kind: "album" | "track", titles: string[], artist: string, album: string) =>
  ({
    kind,
    title: kind === "album" ? album : titles[0],
    artist,
    album,
    tracks: kind === "album" ? titles.map((title) => ({ title, artist, album, duration_secs: null })) : [],
  }) as unknown as ResolvedLink
const albumHas = (files: string[], titles: string[], artist: string, album: string) => {
  const m = matchLink(folder(files), link("album", titles, artist, album))
  return m?.kind === "album" ? m.matched : -1
}
const trackHas = (file: string, title: string, artist: string, album: string) => {
  const m = matchLink(folder([file]), link("track", [title], artist, album))
  return m?.kind === "track" && !!m.file
}

describe("a linked song against a shared file", () => {
  const audio = table.cases.filter((c) => !c.file.endsWith(".jpg"))
  test.each(audio.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const [artist, album] = [c.artist ?? table.artist, c.album ?? table.album]
    expect({ file: c.file, album: albumHas([c.file], [c.library], artist, album) === 1, track: trackHas(c.file, c.library, artist, album) })
      .toEqual({ file: c.file, album: c.owned, track: c.owned })
  })
})

describe("a linked album against a shared folder", () => {
  test.each(table.folders.map((c) => [c.id, c] as const))("%s", (_, c) => {
    const held = c.files.filter((f) => !f.endsWith(".jpg")).length - c.missing.length
    expect(albumHas(c.files, c.library, table.artist, table.album)).toBe(held)
  })

  test("a folder named Artist - Title is the whole album", () => {
    const titles = ["Glass Hours", "Sundial", "Northern Static", "Copper Weather", "Little Ash"]
    for (const shape of [(t: string, i: number) => `0${i + 1} - Velvet Harbor - ${t}.flac`, (t: string, i: number) => `0${i + 1}-velvet_harbor-${t.toLowerCase().replace(/ /g, "_")}.flac`]) {
      expect(albumHas(titles.map(shape), titles, "Velvet Harbor", "Paper Ships")).toBe(5)
    }
  })
})

describe("the oracle, as a linked album", () => {
  test("every pair is what a person means, and nothing main matched goes missing past its reviewed mistakes", () => {
    const now = oracle.pairs.map(([file, title]) => albumHas([file], [title], oracle.artist, oracle.album) === 1)
    const wrong = oracle.pairs.filter(([, , owned], i) => now[i] !== (owned === 1)).map(([f, t]) => `${f} against ${t}`)
    // main's matchLink: the file's title, read without context, by main's key.
    const lost = oracle.pairs
      .filter(([file, title, , , reason], i) => {
        const onMain = main.sameTitle(main.titleKey(main.parseTrackName(file).title), main.titleKey(title))
        return onMain && !now[i] && !(reason in MAINS_MISTAKES)
      })
      .map(([f, t]) => `${f} against ${t}`)
    expect(wrong.slice(0, 30)).toEqual([])
    expect(lost.slice(0, 30)).toEqual([])
    expect(wrong.length + lost.length).toBe(0)
  }, 60_000)
})

// Speed (the thirteenth review): a 20-track link against 100 folders of 20 files, with remaster
// and feat. titles named "01 - Artist - Title". Each file and song is read once and exact keys go
// first; this was 25 s, main's own (much looser) match takes about 10 ms. A re-render is free.
const BUDGET_MS = 600
/** One folder of 20 to 40 files, so a flush of ten stays well inside a frame budget. */
const FOLDER_MS = 15
describe("speed", () => {
  const WORDS = ["Glass", "Harbor", "Copper", "Weather", "Northern", "Static", "Little", "Ash", "Paper", "Moon", "Salt", "Ember", "Tide", "Lantern", "Kestrel", "Waltz"]
  const name = (seed: number, i: number) => `${WORDS[(seed * 7 + i) % WORDS.length]} ${WORDS[(seed * 3 + i * 5 + 1) % WORDS.length]} ${seed}x${i}`
  const decorate = (title: string, i: number) =>
    i % 3 === 0 ? `${title} - 2011 Remaster` : i % 3 === 1 ? `${title} (feat. Bo Rix)` : `${title} (Remastered 2009)`
  const named = (ext: string) =>
    Array.from({ length: 100 }, (_, f) =>
      folder(Array.from({ length: 20 }, (_, i) => `${String(i + 1).padStart(2, "0")} - Velvet Harbor - ${decorate(name(f % 10 === 0 ? 0 : f, i), i)}.${ext}`)),
    )
  const folders = named("flac")
  const titles = Array.from({ length: 20 }, (_, i) => decorate(name(0, i), i + 1))
  const time = (run: () => void) => {
    const start = performance.now()
    run()
    return performance.now() - start
  }
  const onMain = () => {
    const keys = titles.map((t) => main.titleKey(t))
    let matched = 0
    for (const f of folders) {
      const files = (f.files as { name: string }[]).map((x) => main.titleKey(main.parseTrackName(x.name).title))
      matched += keys.filter((k) => files.some((x) => main.sameTitle(x, k))).length
    }
    return matched
  }

  test("a linked album against 100 folders", () => {
    const mainMs = time(onMain)
    const wanted = link("album", titles, "Velvet Harbor", "Paper Ships")
    let full = 0
    const ms = time(() => {
      for (const f of folders) {
        const m = matchLink(f, wanted)
        if (m?.kind === "album" && m.matched === 20) full++
      }
    })
    expect(full).toBe(10)
    expect({ ms: Math.round(ms), mainMs: Math.round(mainMs), within: ms <= BUDGET_MS }).toEqual({ ms: Math.round(ms), mainMs: Math.round(mainMs), within: true })
  }, 120_000)

  // The fourteenth review: compilations and soundtracks, where every track has its own artist and
  // half have a guest, and a 100-track album, against distinct folders.
  const ARTISTS = ["Mira", "Okonkwo", "Bo", "Rix", "Nadia", "Fern", "Quiet", "Orbit", "Ann", "Vale", "Kai", "Lumen"]
  const artistOf = (seed: number, i: number) => `${ARTISTS[(seed + i) % ARTISTS.length]} ${ARTISTS[(seed * 5 + i * 7 + 3) % ARTISTS.length]} ${i}`
  const various = (tracks: number, seed: number) =>
    Array.from({ length: tracks }, (_, i) => ({
      title: `${name(seed, i)}${i % 2 ? " (feat. Bo Rix)" : ""}`,
      artist: artistOf(seed, i),
    }))
  const vaLink = (tracks: { title: string; artist: string }[]) =>
    ({
      kind: "album",
      title: "Night Market Soundtrack",
      artist: "Various Artists",
      album: "Night Market Soundtrack",
      tracks: tracks.map((t) => ({ ...t, album: "Night Market Soundtrack", duration_secs: null })),
    }) as unknown as ResolvedLink
  // The same rip from ten peers, each named its own way, so no folder repeats another's files.
  const EXTS = ["flac", "mp3", "m4a", "ogg", "opus"]
  const number = (i: number, copy: number) => (copy % 2 ? String(i + 1).padStart(3, "0") : String(i + 1).padStart(2, "0"))
  const vaFolder = (tracks: { title: string; artist: string }[], copy: number) =>
    folder(tracks.map((t, i) => `${number(i, copy)} - ${t.artist} - ${t.title}.${EXTS[copy % EXTS.length]}`))
  const each = (folders: Candidate[], wanted: ResolvedLink) => {
    const times = folders.map((f) => time(() => matchLink(f, wanted)))
    const full = folders.filter((f) => {
      const m = matchLink(f, wanted)
      return m?.kind === "album" && m.matched === m.total
    }).length
    const got = { full, worst: Math.round(Math.max(...times)), total: Math.round(times.reduce((a, b) => a + b, 0)) }
    return got
  }
  for (const tracks of [30, 40]) {
    test(`a ${tracks}-track compilation against 100 folders`, () => {
      const wanted = various(tracks, 0)
      const folders = Array.from({ length: 100 }, (_, f) => vaFolder(f % 10 === 0 ? wanted : various(tracks, f), f / 10))
      const got = each(folders, vaLink(wanted))
      expect({ ...got, fast: got.worst <= FOLDER_MS && got.total <= BUDGET_MS }).toEqual({ ...got, full: 10, fast: true })
    }, 120_000)
  }
  test("a 100-track album against 20 folders of 100 files", () => {
    const titles = Array.from({ length: 100 }, (_, i) => decorate(name(1000, i), i))
    const wanted = link("album", titles, "Velvet Harbor", "Paper Ships")
    const folders = Array.from({ length: 20 }, (_, f) =>
      folder(Array.from({ length: 100 }, (_, i) => `${number(i, 1 + f)} - Velvet Harbor - ${decorate(name(f % 5 === 0 ? 1000 : 1000 + f, i), i)}.${EXTS[Math.floor(f / 5) % EXTS.length]}`)),
    )
    const got = each(folders, wanted)
    expect({ ...got, fast: got.worst <= 4 * FOLDER_MS && got.total <= BUDGET_MS }).toEqual({ ...got, full: 4, fast: true })
  }, 120_000)

  // The compilation's reading is the plain one: every file against every song, each with its own
  // context, claimed one to one exact first, as ownership did before it read files once.
  test("a compilation matches as every file read with every track's own context would", () => {
    const wanted = various(24, 3)
    const shapes = [
      (t: { title: string; artist: string }, i: number) => `${number(i, 0)} - ${t.artist} - ${t.title}.flac`,
      (t: { title: string; artist: string }, i: number) => `${number(i, 0)} ${t.title}.flac`,
      (t: { title: string; artist: string }, i: number) => `${number(i, 0)}-${t.artist.toLowerCase().replace(/ /g, "_")}-${t.title.toLowerCase().replace(/[ ()]/g, "_")}.flac`,
      (t: { title: string; artist: string }, i: number) => `${t.artist} - ${t.title} - ${number(i, 0)}.flac`,
      (t: { title: string; artist: string }, i: number) => `${number(i, 0)} - ${t.title} - ${t.artist}.flac`,
    ]
    const plain = (files: string[]) => {
      const tiers = files.map((name) => wanted.map((t) => fileMatch(name, t.title, [t.artist, "Night Market Soundtrack"])))
      const used = wanted.map(() => false)
      const held = files.map(() => false)
      for (const tier of [1, 2, 3])
        files.forEach((_, f) => {
          if (held[f]) return
          const at = tiers[f].findIndex((t, i) => t === tier && !used[i])
          if (at >= 0) [used[at], held[f]] = [true, true]
        })
      return used.filter(Boolean).length
    }
    for (const [k, shape] of shapes.entries()) {
      for (const tracks of [wanted, various(24, 4), [...wanted.slice(0, 12), ...various(12, 5)]]) {
        const files = tracks.map((t, i) => shape(t, i))
        const m = matchLink(folder(files), vaLink(wanted))
        expect({ k, matched: m?.kind === "album" ? m.matched : -1 }).toEqual({ k, matched: plain(files) })
      }
    }
  })

  test("comparing a search's folders gives the page back between folders", async () => {
    const wanted = various(40, 7)
    const folders = Array.from({ length: 60 }, (_, f) => vaFolder(f % 10 === 0 ? wanted : various(40, 100 + f), 5 + f))
    const link = vaLink(wanted)
    scheduleLinks(folders, link)
    expect(folders.every((f) => peekLink(f, link) === undefined)).toBe(true)
    const turns: number[] = []
    let last = performance.now()
    while (folders.some((f) => peekLink(f, link) === undefined)) {
      await new Promise((done) => setTimeout(done, 0))
      const now = performance.now()
      turns.push(now - last)
      last = now
    }
    expect(turns.length).toBeGreaterThan(1)
    expect(Math.max(...turns)).toBeLessThan(50)
    expect(folders.filter((f) => peekLink(f, link)?.kind === "album" && (peekLink(f, link) as { matched: number }).matched === 40).length).toBe(6)
  }, 120_000)

  test("a link pasted during a big search is compared first, and the last link's backlog is dropped", async () => {
    const before = vaLink(various(40, 21))
    const backlog = Array.from({ length: 80 }, (_, f) => vaFolder(various(40, 600 + f), f))
    scheduleLinks(backlog, before)
    const now = vaLink(various(40, 22))
    const fresh = Array.from({ length: 3 }, (_, f) => vaFolder(various(40, 700 + f), f))
    scheduleLinks(fresh, now)
    // The new link's first folder in the very next turn, and the rest in a turn each at most.
    let turns = 0
    while (fresh.some((f) => peekLink(f, now) === undefined)) {
      await new Promise((done) => setTimeout(done, 0))
      if (++turns === 1) expect(peekLink(fresh[0], now)).toBeDefined()
    }
    expect(turns).toBeLessThanOrEqual(fresh.length)
    expect(backlog.filter((f) => peekLink(f, before) !== undefined).length).toBe(0)
  }, 120_000)

  test("a pasted link's list settles in a reorder or two, not one per turn", async () => {
    const wanted = various(40, 31)
    const link = vaLink(wanted)
    // Mostly the release itself, some with half of it, some something else, arriving in two goes.
    const folders = Array.from({ length: 160 }, (_, f) =>
      vaFolder(f % 5 === 1 ? [...wanted.slice(0, 20), ...various(20, 800 + f)] : f % 5 === 3 ? various(40, 900 + f) : wanted, f),
    )
    const arrival = new Map(folders.map((f, i) => [f, i]))
    const byArrival = (a: Candidate, b: Candidate) => (arrival.get(a) ?? 0) - (arrival.get(b) ?? 0)
    let shown: Candidate[] = []
    let reorders = 0
    const draw = (pool: Candidate[]) => {
      const next = rankByLink([...pool], link, byArrival)
      // Only folders already on screen moving count; new ones appearing is the search arriving.
      const kept = next.filter((f) => shown.includes(f))
      if (kept.some((f, i) => f !== shown[i])) reorders++
      shown = next
    }
    let pool = folders.slice(0, 80)
    const stop = subscribeRanks(() => draw(pool))
    const start = performance.now()
    draw(pool)
    scheduleLinks(pool, link)
    await new Promise((done) => setTimeout(done, 0))
    pool = folders
    draw(pool)
    scheduleLinks(pool, link)
    while (folders.some((f) => peekLink(f, link) === undefined)) await new Promise((done) => setTimeout(done, 0))
    await new Promise((done) => setTimeout(done, 0))
    const elapsed = performance.now() - start
    stop()
    // The matches end up on top...
    expect(shown.slice(0, 96).every((f) => (peekLink(f, link) as { matched: number }).matched === 40)).toBe(true)
    // ...in at most one move per quarter second, as main's list moved once or twice.
    expect({ reorders, elapsed: Math.round(elapsed), within: reorders <= 1 + Math.floor(elapsed / 250) }).toEqual({
      reorders,
      elapsed: Math.round(elapsed),
      within: true,
    })
  }, 120_000)

  test("a pasted link's top rows move no more than main's while a big search streams in", async () => {
    const wanted = various(40, 31)
    const link = vaLink(wanted)
    // 600 folders in 60 batches: mostly the release, at all sorts of quality, some with half of
    // it, some something else.
    const folders = Array.from({ length: 600 }, (_, f) => {
      const tracks = f % 5 === 1 ? [...wanted.slice(0, 20), ...various(20, 800 + f)] : f % 5 === 3 ? various(40, 2000 + f) : wanted
      return Object.assign(vaFolder(tracks, f), {
        id: `copy-${String(f).padStart(3, "0")}`,
        audio_files: 40,
        quality_rank: (f * 37) % 11,
        mixed_quality: false,
        free_slot: f % 3 !== 0,
        queue_length: 0,
        avg_speed: (f * 53) % 97,
      })
    })
    const compare = SORTS.quality.compare(fullRelease([], link))
    // A reorder: a row in the top ten ends up below a row that was under it on screen. The list
    // draws the top 16 (ten in view, six more); a row from further down is new there, as is a
    // folder just arrived.
    const movedTop = (before: Candidate[], after: Candidate[]) => {
      const at = new Map(after.map((f, i) => [f, i]))
      return before.slice(0, 10).some((row, i) => {
        const now = at.get(row) ?? -1
        return before.slice(i + 1, 16).some((under) => (at.get(under) ?? Infinity) < now)
      })
    }
    // Ours, re-sorted when the list is told to; main's, re-sorted every turn (each tick here) by
    // all it knew, with folders still to compare last.
    const lists = {
      ours: { shown: [] as Candidate[], times: [] as number[] },
      main: { shown: [] as Candidate[], times: [] as number[] },
    }
    let pool: Candidate[] = []
    const start = performance.now()
    let arrived = 0
    let waiting = 0
    const draw = (which: keyof typeof lists) => {
      const list = lists[which]
      const next =
        which === "ours"
          ? rankByLink([...pool], link, compare)
          : [...pool].sort((x, y) => pendingRelevance(peekLink(x, link)) - pendingRelevance(peekLink(y, link)) || compare(x, y))
      if (movedTop(list.shown, next)) list.times.push(performance.now() - start)
      list.shown = next
      // Every folder still to compare sits below every compared one.
      if (which === "ours") {
        const first = next.findIndex((f) => peekLink(f, link) === undefined)
        if (first >= 0) waiting = Math.max(waiting, next.slice(first).filter((f) => peekLink(f, link) !== undefined && !pool.slice(-10).includes(f)).length)
      }
    }
    const stop = subscribeRanks(() => draw("ours"))
    for (let b = 0; b < 60; b++) {
      pool = folders.slice(0, (b + 1) * 10)
      arrived = performance.now() - start
      draw("ours")
      draw("main")
      scheduleLinks(pool, link)
      // The next batch lands once this one is compared, as a search's do when comparing keeps up.
      while (pool.some((f) => peekLink(f, link) === undefined)) {
        await new Promise((done) => setTimeout(done, 0))
        draw("main")
      }
      await new Promise((done) => setTimeout(done, 0))
      // Nothing of ours moves more than half a second after a batch lands.
      expect(lists.ours.times.filter((t) => t - arrived > 500)).toEqual([])
    }
    stop()
    // Nothing still to compare ever sat above a compared folder, and the release ends on top.
    expect(waiting).toBe(0)
    expect(lists.ours.shown.slice(0, 10).every((f) => (peekLink(f, link) as { matched: number }).matched === 40)).toBe(true)
    const ours = lists.ours.times.length
    const mains = lists.main.times.length
    expect({ ours, mains, within: ours <= Math.max(1, mains / 2) }).toEqual({ ours, mains, within: true })
  }, 120_000)

  test("what's remembered stays bounded", () => {
    const wanted = various(40, 9)
    const link = vaLink(wanted)
    // A 150-folder search against a 40-track compilation once held about 200 MB.
    Bun.gc(true)
    const before = process.memoryUsage().heapUsed
    const kept = Array.from({ length: 150 }, (_, f) => vaFolder(various(40, 500 + f), f))
    for (const f of kept) matchLink(f, link)
    Bun.gc(true)
    const grown = (process.memoryUsage().heapUsed - before) / 1e6
    expect(remembered()).toBeLessThan(100_000)
    expect(grown).toBeLessThan(60)
  }, 120_000)

  test("ownership of 100 folders, and again on a re-render", () => {
    const library = {
      state: "in-library",
      album: "Paper Ships",
      artist: "Velvet Harbor",
      tracks: titles.map((title, i) => ({ title, track: i + 1, disc: null, duration_secs: null })),
    } as unknown as LibraryMatch
    // Files nobody has read yet: an .mp3 of every folder.
    const fresh = named("mp3")
    const ms = time(() => fresh.forEach((f) => ownership(f, library)))
    const again = time(() => fresh.forEach((f) => ownership(f, library)))
    expect(fresh.filter((f) => ownership(f, library)?.complete).length).toBe(10)
    expect({ ms: Math.round(ms), within: ms <= BUDGET_MS }).toEqual({ ms: Math.round(ms), within: true })
    expect(again).toBeLessThan(5)
  }, 120_000)
})
