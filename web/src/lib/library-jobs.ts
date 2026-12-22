import { ApiError, toApiError } from "@/lib/api"
import type { LibraryJob } from "@/lib/api.generated"

/**
 * Library fixes run as jobs on the server: a fix answers `202` with the job at once, and the job
 * ends done (with the trash batch that undoes it) or failed (with why). These start one and wait
 * for it to end, asking again less often the longer it runs.
 */
export async function startJob(method: string, path: string, body?: unknown): Promise<LibraryJob> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!res.ok) throw await toApiError(res)
  return (await res.json()) as LibraryJob
}

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

/** The job once it's no longer running. A failed one throws its reason, with its code. */
export async function jobEnded(job: LibraryJob, read: (id: string) => Promise<LibraryJob> = readJob): Promise<LibraryJob> {
  let now = job
  let wait = 300
  while (now.state === "running") {
    await pause(wait)
    wait = Math.min(wait * 1.5, 3000)
    now = await read(now.id)
  }
  if (now.state === "failed") throw new ApiError(409, now.code ?? "fix-failed", now.error ?? "That didn't work.")
  return now
}

async function readJob(id: string): Promise<LibraryJob> {
  const res = await fetch(`/api/v1/library/jobs/${encodeURIComponent(id)}`)
  if (!res.ok) throw await toApiError(res)
  return (await res.json()) as LibraryJob
}

/** Start a fix and wait for it to end. */
export async function runJob(method: string, path: string, body?: unknown): Promise<LibraryJob> {
  return jobEnded(await startJob(method, path, body))
}
