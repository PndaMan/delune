import { afterAll, beforeAll, describe, expect, test } from "bun:test"

import { ALMOST, UploadError, uploadFiles } from "@/lib/upload"

// A delune that takes uploads in pieces the way the server does (crates/delune-server/src/uploads.rs),
// with faults scripted on the way. The same table of faults as iOS's UploadFaultTests.

type Answer = { status: number; body: string } | "dropped"
type Fault = { name: string; answer: (arrived: Uint8Array, server: Server, index: number) => Answer }

const json = (status: number, body: unknown): Answer => ({ status, body: JSON.stringify(body) })
const said = (status: number, code: string) => json(status, { code, message: code })

const FAULTS: Fault[] = [
  { name: "dropped", answer: () => "dropped" },
  { name: "server error", answer: () => ({ status: 500, body: "" }) },
  { name: "bad gateway", answer: () => ({ status: 502, body: "<html>proxy</html>" }) },
  { name: "unavailable", answer: () => ({ status: 503, body: "" }) },
  { name: "timed out", answer: () => ({ status: 504, body: "" }) },
  { name: "a proxy's 400", answer: () => ({ status: 400, body: "<html>bad request</html>" }) },
  {
    name: "cut off halfway",
    // The server keeps what arrived of a piece cut off.
    answer: (arrived, server, index) => {
      server.append(index, arrived.slice(0, Math.floor(arrived.length / 2)))
      return said(400, "interrupted")
    },
  },
  { name: "still arriving", answer: () => said(409, "busy") },
  { name: "damaged", answer: () => said(422, "bad-checksum") },
]

class Server {
  stored = new Map<number, Uint8Array>()
  made: string[] = []
  finished = new Map<string, string>()
  sessions = 0
  pieces = 0
  finishes = 0
  digests = 0
  pieceFault: (attempt: number) => Fault | undefined = () => undefined
  finishFault: (attempt: number) => Answer | undefined = () => undefined

  append(index: number, bytes: Uint8Array) {
    const had = this.stored.get(index) ?? new Uint8Array()
    const both = new Uint8Array(had.length + bytes.length)
    both.set(had)
    both.set(bytes, had.length)
    this.stored.set(index, both)
  }

  async piece(url: URL, body: Blob, headers: Map<string, string>): Promise<Answer> {
    this.pieces += 1
    const index = Number(url.pathname.split("/").at(-1))
    const offset = Number(url.searchParams.get("offset"))
    const bytes = new Uint8Array(await body.arrayBuffer())
    const fault = this.pieceFault(this.pieces)
    if (fault) return fault.answer(bytes, this, index)
    if (headers.has("content-digest")) this.digests += 1
    const had = this.stored.get(index)?.length ?? 0
    if (offset !== had) return json(409, { received: had })
    this.append(index, bytes)
    return json(200, { received: had + bytes.length })
  }

  finish(id: string, body: { sizes?: number[] }): Answer {
    this.finishes += 1
    const scripted = this.finishFault(this.finishes)
    if (scripted) return scripted
    if (this.finished.has(id)) return json(200, { id: this.finished.get(id) })
    const sizes = body.sizes ?? []
    const count = Math.max(sizes.length, ...[...this.stored.keys()].map((k) => k + 1))
    const here = Array.from({ length: count }, (_, i) => this.stored.get(i)?.length ?? 0)
    if (here.some((n, i) => n !== (sizes[i] ?? 0))) return json(409, { code: "incomplete", received: here })
    const job = `job-${this.made.length + 1}`
    this.made.push(job)
    this.finished.set(id, job)
    return json(200, { id: job })
  }
}

let server = new Server()

class FakeRequest {
  status = 0
  responseText = ""
  timeout = 0
  upload: { onprogress?: (e: { loaded: number }) => void } = {}
  onload?: () => void
  onerror?: () => void
  ontimeout?: () => void
  private url = ""
  private headers = new Map<string, string>()
  open(_method: string, url: string) {
    this.url = url
  }
  setRequestHeader(name: string, value: string) {
    this.headers.set(name.toLowerCase(), value)
  }
  abort() {}
  send(body: Blob) {
    void server.piece(new URL(this.url, "http://delune.test"), body, this.headers).then((answer) => {
      if (answer === "dropped") return this.onerror?.()
      this.upload.onprogress?.({ loaded: body.size })
      this.status = answer.status
      this.responseText = answer.body
      this.onload?.()
    })
  }
}

const realFetch = globalThis.fetch
const realTimeout = globalThis.setTimeout
beforeAll(() => {
  ;(globalThis as { XMLHttpRequest?: unknown }).XMLHttpRequest = FakeRequest
  // Waits between tries take no time here.
  ;(globalThis as { setTimeout: unknown }).setTimeout = (run: () => void) => {
    queueMicrotask(run)
    return 0
  }
  globalThis.fetch = (async (input: string, init?: RequestInit) => {
    const url = new URL(input, "http://delune.test")
    if (init?.method === "POST" && url.pathname === "/api/v1/uploads/sessions") {
      server.sessions += 1
      return Response.json({ id: `s${server.sessions}`, max_chunk: 1000 })
    }
    if (init?.method === "POST" && url.pathname.endsWith("/finish")) {
      const id = url.pathname.split("/").at(-2) ?? ""
      const answer = server.finish(id, JSON.parse(String(init.body)) as { sizes?: number[] })
      if (answer === "dropped") throw new TypeError("Failed to fetch")
      return new Response(answer.body, { status: answer.status })
    }
    if (init?.method === "DELETE") return new Response(null, { status: 204 })
    return new Response("", { status: 404 })
  }) as typeof fetch
})
afterAll(() => {
  globalThis.fetch = realFetch
  globalThis.setTimeout = realTimeout
})

const bytes = (n: number, seed = 0) => Uint8Array.from({ length: n }, (_, i) => (i * 31 + seed) % 251)
const SHAPES = [[3000], [500, 2500, 0], [1000], [10, 10, 10, 10]]

async function upload(sizes: number[]) {
  const contents = sizes.map((n, i) => bytes(n, i))
  const files = contents.map((c, i) => new File([c], `0${i + 1} Glass Hours.flac`))
  const progress: number[] = []
  const job = await uploadFiles(files, { title: "Glass Hours", artist: null, follow: false, target_album: null }, (p) => progress.push(p), new AbortController().signal)
  return { job, contents, progress }
}

function whole(contents: Uint8Array[]) {
  contents.forEach((c, i) => {
    if (c.length) expect(server.stored.get(i)).toEqual(c)
  })
}

describe("a fault on a piece is got over", () => {
  const cases = FAULTS.flatMap((fault) => [1, 2, 3].flatMap((at) => SHAPES.map((shape) => [fault.name, at, shape, fault] as const)))
  test.each(cases)("%s at piece %d, files %j", async (_, at, shape, fault) => {
    server = new Server()
    server.pieceFault = (n) => (n === at ? fault : undefined)
    const { job, contents, progress } = await upload(shape)
    expect(job.id).toBe("job-1")
    whole(contents)
    expect(server.made).toEqual(["job-1"])
    expect(progress.slice(0, -1).every((p) => p <= ALMOST)).toBe(true)
    expect(progress.at(-1)).toBe(1)
  })
})

describe("a fault on the finish is got over", () => {
  const faults: [string, (server: Server) => Answer][] = [
    ["dropped", () => "dropped"],
    ["bad gateway", () => ({ status: 502, body: "" })],
    ["a proxy's 400", () => ({ status: 400, body: "" })],
    ["still arriving", () => said(409, "busy")],
    [
      // It went through, and the answer was lost: finishing again is the same download.
      "answer lost",
      (s) => {
        s.finishFault = () => undefined
        const made = s.finish("s1", { sizes: [2000] })
        expect(made).not.toBe("dropped")
        return "dropped"
      },
    ],
  ]
  test.each(faults)("%s", async (_, fault) => {
    server = new Server()
    server.finishFault = (n) => (n === 1 ? fault(server) : undefined)
    const { job, contents, progress } = await upload([2000])
    whole(contents)
    expect(server.made).toEqual(["job-1"])
    expect(job.id).toBe("job-1")
    expect(server.sessions).toBe(1)
    expect(progress.slice(0, -1).every((p) => p <= ALMOST)).toBe(true)
  })
})

describe("a partial upload is never done", () => {
  test.each([0, 1, 999, 1999])("the server kept %d bytes of the first file", async (kept) => {
    server = new Server()
    server.finishFault = (n) => {
      if (n === 1) server.stored.set(0, (server.stored.get(0) ?? new Uint8Array()).slice(0, kept))
      return undefined
    }
    const { contents, progress } = await upload([2000, 300])
    whole(contents)
    expect(server.finishes).toBe(2)
    expect(server.made).toHaveLength(1)
    expect(progress.slice(0, -1).every((p) => p <= ALMOST)).toBe(true)
  })

  test("every byte sent and the finish never answered isn't done", async () => {
    server = new Server()
    server.finishFault = () => "dropped"
    const progress: number[] = []
    const files = [new File([bytes(100)], "01.flac")]
    const sent = uploadFiles(files, { title: null, artist: null, follow: false, target_album: null }, (p) => progress.push(p), new AbortController().signal)
    expect(sent).rejects.toThrow(UploadError)
    await sent.catch(() => {})
    expect(progress.every((p) => p < 1)).toBe(true)
    expect(server.made).toHaveLength(0)
  })
})

describe("a refusal stops, and is never done", () => {
  test.each([
    [403, "not-allowed"],
    [413, "too-big"],
    [400, "upload-failed"],
    [404, "no-upload"],
  ] as const)("%d %s", async (status, code) => {
    server = new Server()
    server.pieceFault = () => ({ name: code, answer: () => json(status, { code, message: "No." }) })
    const progress: number[] = []
    const files = [new File([bytes(100)], "01.flac")]
    const sent = uploadFiles(files, { title: null, artist: null, follow: false, target_album: null }, (p) => progress.push(p), new AbortController().signal)
    expect(sent).rejects.toThrow("No.")
    await sent.catch(() => {})
    expect(server.pieces).toBe(1)
    expect(server.made).toHaveLength(0)
    expect(progress.every((p) => p < 1)).toBe(true)
  })

  test("a server with more of a file than it holds is a mix-up, not done", async () => {
    server = new Server()
    server.pieceFault = (n) => (n === 1 ? { name: "more", answer: () => json(409, { received: 5000 }) } : undefined)
    const files = [new File([bytes(100)], "01.flac")]
    expect(uploadFiles(files, { title: null, artist: null, follow: false, target_album: null }, () => {}, new AbortController().signal)).rejects.toThrow(UploadError)
  })
})
