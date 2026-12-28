import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import {
  api,
  type Candidate,
  type CandidateFile,
  type DownloadJob,
  type DownloadJobRequest,
  type JobFile,
  type Me,
  type TargetAlbum,
  toApiError,
} from "@/lib/api"
import { plural } from "@/lib/format"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import type { BulkResult, ClearDownloads } from "@/lib/api.generated"
import { isStarting, markStarting, type OptimisticStart, useOptimisticStart, useWithStarts } from "@/lib/optimistic"
import { plainLine } from "@/lib/plain-reason"
import { useUndoableRemoval, withoutId } from "@/lib/removal"
import { useMe } from "@/lib/session"

const DOWNLOADS = ["downloads"]

/** All download jobs: refreshed by progress events, or polled while those are down. */
export function useDownloads() {
  const live = useStreamLive()
  // Downloads just asked for show at once, starting, until the server's own take over.
  const select = useWithStarts<DownloadJob[]>(DOWNLOADS)
  return useQuery({
    queryKey: DOWNLOADS,
    select,
    queryFn: ({ signal }) => api.downloads(signal),
    refetchInterval: (query) =>
      fallback(
        live,
        query.state.data?.some((job) => job.status === "queued" || job.status === "downloading") ? 1_000 : 5_000,
      ),
  })
}

/**
 * Put a job the server just answered with into the list, so it shows now rather than after
 * the list is fetched again (which still follows, without holding up the button).
 */
export function putJob(client: QueryClient, job: DownloadJob) {
  client.setQueryData<DownloadJob[]>(["downloads"], (jobs) =>
    jobs?.some((j) => j.id === job.id) ? jobs.map((j) => (j.id === job.id ? job : j)) : jobs && [job, ...jobs],
  )
  void client.invalidateQueries({ queryKey: ["downloads"] })
}

/** A job as it looks the moment it's asked for, before the server has made it. */
export function placeholderJob(
  request: Pick<DownloadJobRequest, "username" | "folder" | "title" | "parent" | "files"> &
    Partial<Pick<DownloadJobRequest, "target_album">>,
  requestedBy: string,
  id = `starting:${request.username}\u0000${request.folder}`,
): DownloadJob {
  return markStarting({
    id,
    username: request.username,
    folder: request.folder,
    title: request.title,
    parent: request.parent,
    created_at: Math.floor(Date.now() / 1000),
    status: "queued",
    files: request.files.map((f) => ({
      path: f.path,
      name: f.path.split(/[\\/]/).pop() || f.path,
      size: f.size,
      status: "waiting",
      bytes: 0,
      place_in_queue: null,
      error: null,
    })),
    bytes: 0,
    total_bytes: request.files.reduce((sum, f) => sum + f.size, 0),
    review: "waiting",
    requested_by: requestedBy,
    imported_to: null,
    imported_at: null,
    priority: 0,
    error: null,
    waiting_for_slot: null,
    hunt_id: null,
    faults_accepted: false,
    join_to: null,
    put_after: null,
    finding_another: false,
    last_line: null,
    target_album: request.target_album ?? null,
    import_queued: false,
    import_error: null,
  })
}

/** The jobs with this one added at the top, unless the same folder is already going. */
export const withJob =
  (job: DownloadJob) =>
  (jobs: DownloadJob[] = []): DownloadJob[] =>
    jobs.some((j) => j.id === job.id || (j.username === job.username && j.folder === job.folder && j.status !== "cancelled"))
      ? jobs
      : [job, ...jobs]

/** What a download asks the server for. `files` narrows it, e.g. to one track; `target` is the
 * library album they fill in. */
export function downloadRequest(
  candidate: Candidate,
  files?: CandidateFile[],
  target?: TargetAlbum | null,
): DownloadJobRequest {
  return {
    username: candidate.username,
    folder: candidate.folder,
    title: candidate.title,
    parent: candidate.parent,
    // Audio plus artwork, cue sheets and logs: everything a review might need.
    files: (files ?? candidate.files).map((f) => ({ path: f.path, size: f.size })),
    target_album: target ?? null,
  }
}

type Start = { candidate: Candidate; files?: CandidateFile[]; target?: TargetAlbum | null }

/** Shows in Downloads the moment it's tapped; the screen says why if the server says no. */
export const startDownloadOptions = (
  me: Pick<Me, "username">,
): OptimisticStart<Start, DownloadJob, DownloadJob[]> => ({
  queryKey: DOWNLOADS,
  quiet: true,
  start: ({ candidate, files, target }: Start) => api.startDownload(downloadRequest(candidate, files, target)),
  show: ({ candidate, files, target }) =>
    withJob(placeholderJob(downloadRequest(candidate, files, target), me.username)),
  label: ({ candidate }) => candidate.title,
  key: ({ candidate }) => `${candidate.username}\u0000${candidate.folder}`,
})

export function useStartDownload() {
  return useOptimisticStart(startDownloadOptions(useMe()))
}

type Toggle = { id: string; action: "stop" | "resume" | "prioritise" }

/** The job as it looks the moment Pause or Resume is tapped. */
export const toggled =
  ({ id, action }: Toggle) =>
  (jobs: DownloadJob[] | undefined): DownloadJob[] | undefined =>
    action === "prioritise"
      ? jobs
      : jobs?.map((job) =>
          job.id === id ? { ...job, status: action === "stop" ? ("cancelled" as const) : ("queued" as const), error: null } : job,
        )

/**
 * Stop a running download (keeping what arrived) or resume a stopped or failed one. The row flips at
 * once; a refusal puts it back and the mutation cache's toast says why.
 */
export function useToggleDownload() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: async ({ id, action }: Toggle) => {
      // A job still starting has nothing on the server to act on yet.
      if (isPlaceholderId(id)) return
      const res = await fetch(`/api/v1/downloads/${encodeURIComponent(id)}/${action}`, { method: "POST" })
      if (!res.ok) throw await toApiError(res)
    },
    onMutate: async (vars: Toggle) => {
      await client.cancelQueries({ queryKey: DOWNLOADS })
      const before = client.getQueryData<DownloadJob[]>(DOWNLOADS)
      client.setQueryData<DownloadJob[]>(DOWNLOADS, toggled(vars))
      return { before }
    },
    onError: (_error, _vars, context) => {
      if (context?.before) client.setQueryData(DOWNLOADS, context.before)
    },
    // Settle on the server's answer; the list follows without holding up the button.
    onSettled: () => void client.invalidateQueries({ queryKey: DOWNLOADS }),
  })
}

/**
 * Try the same album again from someone else. The search runs on the server, which picks
 * the best copy from anyone this album hasn't already failed with. A starting row shows at
 * once, in the stopped job's place, until the server's new job takes over.
 */
export const anotherSourceOptions = (): OptimisticStart<string, DownloadJob, DownloadJob[]> => ({
  queryKey: DOWNLOADS,
  // The stopped job's row says why itself.
  quiet: true,
  start: (id: string) => api.anotherSource(id),
  show: (id) => (jobs: DownloadJob[] | undefined) => {
    const from = jobs?.find((j) => j.id === id)
    if (!from) return jobs
    const next = placeholderJob({ ...from, username: "" }, from.requested_by ?? "", `starting:another:${id}`)
    return jobs?.flatMap((j) => (j.id === id ? [next] : [j]))
  },
  alsoRefresh: [{ queryKey: ["hunts"] }],
})

export function useAnotherSource() {
  return useOptimisticStart(anotherSourceOptions())
}

/** Whether a job id is a placeholder's, with nothing on the server yet. */
export const isPlaceholderId = (id: string) => id.startsWith("starting:")


/** Delete with Undo (Mail): the row goes at once and the server hears when the toast goes. */
export function useUndoableRemoveDownload(message = "Deleted") {
  return useUndoableRemoval(
    {
      queryKey: DOWNLOADS,
      remove: (id: string) => (isPlaceholderId(id) ? Promise.resolve() : api.removeDownload(id)),
      drop: withoutId<DownloadJob>(),
      alsoRefresh: [["hunts"], ["requests"]],
    },
    message,
  )
}

/** The job downloading this exact folder from this person, if any. Cancelled jobs don't count. */
export function jobForCandidate(jobs: DownloadJob[], candidate: Candidate): DownloadJob | undefined {
  return jobs.find(
    (job) => job.username === candidate.username && job.folder === candidate.folder && job.status !== "cancelled",
  )
}

const normalise = (s: string | null | undefined) =>
  (s ?? "")
    .toLowerCase()
    .replace(/[([{][^)\]}]*[)\]}]/g, "")
    .replace(/[^a-z0-9]/g, "")

/** A job for the same album from anyone, matched loosely by title and artist folder. */
export function jobForAlbum(jobs: DownloadJob[], candidate: Candidate): DownloadJob | undefined {
  const title = normalise(candidate.title)
  if (title.length < 3) return undefined
  return jobs.find((job) => job.status !== "cancelled" && normalise(job.title).includes(title))
}

/** Where a job is, in a few words: the same words as on iPhone. */
const AUDIO_FILE = /\.(flac|alac|wav|aiff?|mp3|m4a|aac|opus|ogg|oga|wv|ape|dsf)$/i

export function describeJob(job: DownloadJob): string {
  if (isStarting(job)) return "Starting"
  const tracks = job.files.filter((f) => AUDIO_FILE.test(f.name))
  const done = tracks.filter((f) => f.status === "done").length
  const active = job.files.find((f) => !["waiting", "done", "failed", "cancelled"].includes(f.status))
  switch (job.status) {
    case "ready":
      return job.review === "checking" || job.review === "waiting"
        ? "Checking the files"
        : "Ready for review"
    case "cancelled":
      return "Stopped"
    case "imported":
      return "In your library"
    case "failed": {
      // Once, in plain words ("anna is offline"); the files only add a reason that differs.
      if (job.error) return plainError(job, job.error)
      const failed = job.files.filter((f) => f.status === "failed")
      const first = failed.find((f) => f.error)?.error
      return first ? plainError(job, first) : `${plural(failed.length, "file")} failed`
    }
    case "downloading":
      return `Track ${Math.min(done + 1, Math.max(tracks.length, 1))} of ${Math.max(tracks.length, 1)} from ${job.username}`
    case "queued":
      if (job.waiting_for_slot) {
        return job.waiting_for_slot === 1 ? "Next up" : `Number ${job.waiting_for_slot} in line`
      }
      return describeWaiting(job.username, active)
  }
}

const plainError = (job: DownloadJob, error: string) => plainLine(error, { who: job.username }) ?? error.trim()

/** A file's own reason, in plain words, only when the job's line doesn't say it already. */
export function fileReason(file: JobFile, job: DownloadJob): string | null {
  if (!file.error?.trim()) return null
  const plain = plainError(job, file.error)
  return plain === describeJob(job) ? null : plain
}

function describeWaiting(username: string, file: JobFile | undefined): string {
  if (!file || file.status === "connecting" || file.status === "waiting") return `Connecting to ${username}`
  if (file.status === "queued") {
    return file.place_in_queue ? `Number ${file.place_in_queue} in ${username}'s queue` : `In ${username}'s queue`
  }
  return `${username} is about to start`
}

type BulkAction = "clear-finished" | "clear-failed" | "pause-all"

/** The jobs as they'll be once a bulk action goes through: only those this person may touch change. */
export const withBulk =
  (action: BulkAction, me: Pick<Me, "username" | "permissions">) =>
  (jobs: DownloadJob[] | undefined): DownloadJob[] | undefined => {
    const mine = (job: DownloadJob) => me.permissions.delete || job.requested_by === me.username
    if (action === "pause-all") {
      return jobs?.map((j) =>
        mine(j) && (j.status === "queued" || j.status === "downloading")
          ? markStarting({ ...j, status: "cancelled" as const })
          : j,
      )
    }
    const gone = (job: DownloadJob) =>
      action === "clear-finished" ? job.status === "imported" : job.status === "failed" || job.status === "cancelled"
    return jobs?.filter((j) => !(mine(j) && gone(j)))
  }

const BULK_LABEL: Record<BulkAction, string> = {
  "clear-finished": "Clear finished",
  "clear-failed": "Clear failed",
  "pause-all": "Pause all",
}

/** Clear every finished or every failed download, or pause everything running: all of yours, or anyone's if you may. */
export const bulkDownloadsOptions = (
  me: Pick<Me, "username" | "permissions">,
): OptimisticStart<BulkAction, BulkResult, DownloadJob[]> => ({
  queryKey: DOWNLOADS,
  // The page says why itself.
  quiet: true,
  start: async (action: BulkAction): Promise<BulkResult> => {
    const res =
      action === "pause-all"
        ? await fetch("/api/v1/downloads/pause-all", { method: "POST" })
        : await fetch("/api/v1/downloads/clear", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ which: action === "clear-finished" ? "finished" : "failed" } satisfies ClearDownloads),
          })
    if (!res.ok) throw await toApiError(res)
    return (await res.json()) as BulkResult
  },
  show: (action) => withBulk(action, me),
  label: (action) => BULK_LABEL[action],
  alsoRefresh: [{ queryKey: ["hunts"] }],
})

export function useBulkDownloads() {
  return useOptimisticStart(bulkDownloadsOptions(useMe()))
}

/**
 * Clear every failed (or finished) download with Undo, as Mail clears a folder: the rows go at once
 * and the server hears when the toast goes.
 */
export function useUndoableClear() {
  const me = useMe()
  return useUndoableRemoval<"clear-finished" | "clear-failed", DownloadJob[]>(
    {
      queryKey: DOWNLOADS,
      remove: (action) => bulkDownloadsOptions(me).start(action),
      drop: (jobs, action) => withBulk(action, me)(jobs) ?? jobs,
      alsoRefresh: [["hunts"]],
    },
    "Cleared",
  )
}
