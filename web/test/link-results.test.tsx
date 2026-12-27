// Search results for a pasted link: what a row says before and after its folder is compared.
import { describe, expect, test } from "bun:test"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { renderToString } from "react-dom/server"

import { ResultRow } from "@/components/results/result-row"
import type { Candidate, ResolvedLink } from "@/lib/api"
import { matchLink, ResolvedContext } from "@/lib/tracklist"

const titles = Array.from({ length: 40 }, (_, i) => `Lantern Song ${i + 1}`)
const link = {
  kind: "album",
  title: "Harbor Lights",
  artist: "Juniper Vale",
  album: "Harbor Lights",
  tracks: titles.map((title) => ({ title, artist: "Juniper Vale", album: "Harbor Lights", duration_secs: null })),
} as unknown as ResolvedLink

const folder = (id: string, names: string[]) =>
  ({
    id,
    username: "marlow",
    folder: `Juniper Vale\\${id}`,
    title: id,
    parent: "Juniper Vale",
    files: names.map((name) => ({ name, path: name, audio: true, size: 1, quality: null })),
    audio_files: names.length,
    total_bytes: 1,
    duration_secs: null,
    quality: null,
    quality_label: "FLAC",
    quality_rank: 0,
    mixed_quality: false,
    has_cover: false,
    free_slot: true,
    avg_speed: 0,
    queue_length: 0,
    peer: null,
  }) as unknown as Candidate

// Six of the forty, then other music.
const partial = (id: string) =>
  folder(id, [...titles.slice(0, 6), ...Array.from({ length: 34 }, (_, i) => `Other Tide ${i + 1}`)].map((t, i) => `${String(i + 1).padStart(2, "0")} - ${t}.flac`))

function draw(c: Candidate, resolved: ResolvedLink | null) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  return renderToString(
    <QueryClientProvider client={client}>
      <ResolvedContext.Provider value={resolved}>
        <ResultRow candidate={c} selected={false} onOpen={() => {}} onOpenCopy={() => {}} onHover={() => {}} />
      </ResolvedContext.Provider>
    </QueryClientProvider>,
  )
}

describe("a pasted link's rows", () => {
  test("a folder still to compare says nothing about tracks, rather than its own count", () => {
    const html = draw(partial("waiting"), link)
    expect(html).not.toContain("40 tracks")
    expect(html).not.toContain(" of 40")
  })
  test("once compared, it says how much of the release it holds", () => {
    const c = partial("compared")
    matchLink(c, link)
    expect(draw(c, link)).toContain("6<!-- --> of <!-- -->40")
  })
  test("without a link, a row counts its tracks", () => {
    expect(draw(partial("plain"), null)).toContain("40 tracks")
  })
})
