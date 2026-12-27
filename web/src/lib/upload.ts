import type { DownloadJob, FinishUpload, UploadSession } from "@/lib/api.generated"

// Uploads go up in pieces. Proxies in front of delune refuse large requests
// (Cloudflare stops at 100 MB) and cut off slow ones (Traefik after a minute), so no
// piece is big or slow, and a piece that fails is sent again from where it stopped.

const MB = 1024 * 1024
const MIN_PIECE = 1 * MB
const FIRST_PIECE = 8 * MB
/** Each piece aims to take about this long. */
const PIECE_SECONDS = 10
const RETRIES = 8

export class UploadError extends Error {}

type Piece = { status: number; body: string }

function send(
  url: string,
  data: Blob,
  digest: string | null,
  onSent: (bytes: number) => void,
  signal: AbortSignal,
): Promise<Piece> {
  return new Promise((resolve, reject) => {
    const request = new XMLHttpRequest()
    request.open("PUT", url)
    request.setRequestHeader("Content-Type", "application/octet-stream")
    if (digest) request.setRequestHeader("Content-Digest", digest)
    request.timeout = 5 * 60_000
    request.upload.onprogress = (e) => onSent(e.loaded)
    request.onload = () => resolve({ status: request.status, body: request.responseText })
    request.onerror = () => resolve({ status: 0, body: "" })
    request.ontimeout = () => resolve({ status: 0, body: "" })
    const abort = () => {
      request.abort()
      reject(new DOMException("Stopped", "AbortError"))
    }
    if (signal.aborted) return abort()
    signal.addEventListener("abort", abort, { once: true })
    request.send(data)
  })
}

/** `sha-256=:<base64>:` of a piece (RFC 9530), so the server lets go of one damaged on the way. Null
 * where the browser has no WebCrypto (a plain-http address). */
async function digestOf(data: Blob): Promise<string | null> {
  const subtle = globalThis.crypto?.subtle
  if (!subtle) return null
  const hash = new Uint8Array(await subtle.digest("SHA-256", await data.arrayBuffer()))
  let binary = ""
  for (const byte of hash) binary += String.fromCharCode(byte)
  return `sha-256=:${btoa(binary)}:`
}

const wait = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const timer = globalThis.setTimeout(resolve, ms)
    signal.addEventListener("abort", () => {
      globalThis.clearTimeout(timer)
      reject(new DOMException("Stopped", "AbortError"))
    })
  })

function parsed(body: string): { code?: string; message?: string; received?: unknown } {
  try {
    return (JSON.parse(body) as object) ?? {}
  } catch {
    return {}
  }
}

function messageOf(body: string, fallback: string) {
  return parsed(body).message ?? fallback
}

/** As far as progress goes before the server has said it has every byte. */
export const ALMOST = 0.99

/** A refusal from delune: stop. Anything else (a dropped connection, a proxy's error page, a piece
 * cut off on the way) is tried again. A 400 is delune's only when it says why. */
function refused(result: Piece): boolean {
  if (result.status === 400) {
    const code = parsed(result.body).code
    return !!code && code !== "interrupted"
  }
  return [401, 403, 404, 413].includes(result.status)
}

/**
 * Send `files` to delune and turn them into a download. `onProgress` gets the share
 * sent so far, from 0 to 1; it reaches 1 only once the server has every byte.
 */
export async function uploadFiles(
  files: File[],
  details: FinishUpload,
  onProgress: (share: number) => void,
  signal: AbortSignal,
): Promise<DownloadJob> {
  const started = await fetch("/api/v1/uploads/sessions", { method: "POST", signal })
  const text = await started.text()
  if (!started.ok) throw new UploadError(messageOf(text, "The upload couldn't start."))
  const session = JSON.parse(text) as UploadSession
  const total = Math.max(
    1,
    files.reduce((n, f) => n + f.size, 0),
  )
  const report = (share: number) => onProgress(Math.min(ALMOST, share))
  /** How much of each file the server has. */
  const received = files.map(() => 0)
  const sent = () => received.reduce((n, r, i) => n + Math.min(r, files[i].size), 0)
  let piece = Math.min(FIRST_PIECE, session.max_chunk)
  let failures = 0
  const retry = async () => {
    failures += 1
    if (failures > RETRIES) throw new UploadError("Connection lost")
    piece = Math.max(MIN_PIECE, Math.floor(piece / 2))
    await wait(Math.min(30_000, 1000 * 2 ** (failures - 1)), signal)
  }

  try {
    for (;;) {
      for (const [index, file] of files.entries()) {
        // An empty file still goes up once, so the server knows of it.
        let first = received[index] === 0
        while (received[index] < file.size || (first && file.size === 0)) {
          first = false
          const offset = received[index]
          const size = Math.min(piece, file.size - offset)
          const url =
            `/api/v1/uploads/sessions/${session.id}/files/${index}` +
            `?name=${encodeURIComponent(file.webkitRelativePath || file.name)}&offset=${offset}`
          const begun = performance.now()
          const data = file.slice(offset, offset + size)
          const result = await send(url, data, await digestOf(data), (bytes) => report((sent() + bytes) / total), signal)
          const got = parsed(result.body).received
          if ((result.status === 200 || result.status === 409) && typeof got === "number") {
            // More than the file holds: what the server has isn't this file.
            if (got > file.size) throw new UploadError("The upload got mixed up. Try again.")
            // 409: the server has a different amount than we thought; carry on from there.
            if (result.status === 200) {
              // Size the next piece to take about PIECE_SECONDS on this connection.
              const perSecond = size / Math.max(0.2, (performance.now() - begun) / 1000)
              piece = Math.max(MIN_PIECE, Math.min(session.max_chunk, Math.round(perSecond * PIECE_SECONDS)))
              failures = 0
            }
            received[index] = got
            report(sent() / total)
            continue
          }
          if (refused(result)) throw new UploadError(messageOf(result.body, "The upload was refused."))
          // Dropped connection, a proxy's error, a timeout, or the last try still arriving:
          // smaller pieces, and try again.
          await retry()
        }
      }

      report(sent() / total)
      // The finish says how big each file is: the server refuses one with any byte missing, and
      // answers a finish sent again (its answer lost) with the same download.
      let answer: Piece
      try {
        const response = await fetch(`/api/v1/uploads/sessions/${session.id}/finish`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ ...details, sizes: files.map((f) => f.size) } satisfies FinishUpload),
          signal,
        })
        answer = { status: response.status, body: await response.text() }
      } catch (error) {
        if (signal.aborted) throw error
        answer = { status: 0, body: "" }
      }
      if (answer.status === 200) {
        onProgress(1)
        return JSON.parse(answer.body) as DownloadJob
      }
      const missing = parsed(answer.body)
      if (answer.status === 409 && missing.code === "incomplete" && Array.isArray(missing.received)) {
        // Send what's missing, then finish again.
        const had = files.map((_, i) => Number((missing.received as unknown[])[i] ?? 0))
        if (had.some((n, i) => n > files[i].size)) throw new UploadError("The upload got mixed up. Try again.")
        had.forEach((n, i) => (received[i] = n))
        await retry()
        continue
      }
      if (refused(answer)) throw new UploadError(messageOf(answer.body, "The upload couldn't be finished."))
      await retry()
    }
  } catch (error) {
    void fetch(`/api/v1/uploads/sessions/${session.id}`, {
      method: "DELETE",
    }).catch(() => {})
    throw error
  }
}
