import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { api, type Candidate, type CandidateFile, type DownloadJob, type JobFile, toApiError } from "@/lib/api"
import { plural } from "@/lib/format"
import { useStreamLive } from "@/lib/live"
import { fallback } from "@/lib/live-topics"
import type { BulkResult, ClearDownloads } from "@/lib/api.generated"
import { useRemoval, withoutId } from "@/lib/removal"

/** All download jobs: refreshed by progress events, or polled while those are down. */
export function useDownloads() {
  const live = useStreamLive()
  return useQuery({
    queryKey: ["downloads"],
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

export function useStartDownload() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    /** `files` narrows the download, e.g. to one track; by default it's the whole folder. */
    mutationFn: ({ candidate, files }: { candidate: Candidate; files?: CandidateFile[] }) =>
      api.startDownload({
        username: candidate.username,
        folder: candidate.folder,
        title: candidate.title,
        parent: candidate.parent,
        // Audio plus artwork, cue sheets and logs: everything a review might need.
        files: (files ?? candidate.files).map((f) => ({ path: f.path, size: f.size })),
      }),
    onSuccess: (job) => putJob(client, job),
  })
}

/** Stop a running download (keeping what arrived) or resume a stopped or failed one. */
export function useToggleDownload() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: async ({ id, action }: { id: string; action: "stop" | "resume" | "prioritise" }) => {
      const res = await fetch(`/api/v1/downloads/${encodeURIComponent(id)}/${action}`, { method: "POST" })
      if (!res.ok) throw await toApiError(res)
    },
    // Settle on the server's answer; the list follows without holding up the button.
    onSuccess: () => void client.invalidateQueries({ queryKey: ["downloads"] }),
  })
}

/**
 * Try the same album again from someone else. The search runs on the server, which picks
 * the best copy from anyone this album hasn't already failed with.
 */
export function useAnotherSource() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => api.anotherSource(id),
    onSuccess: (job) => putJob(client, job),
  })
}

/** Delete a download and its files: gone from the list at once, back with a toast if it fails. */
export function useRemoveDownload() {
  return useRemoval({
    queryKey: ["downloads"],
    remove: (id: string) => api.removeDownload(id),
    drop: withoutId<DownloadJob>(),
    alsoRefresh: [["hunts"], ["requests"]],
  })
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

/** One sentence describing where a job is, from the reader's point of view. */
const AUDIO_FILE = /\.(flac|alac|wav|aiff?|mp3|m4a|aac|opus|ogg|oga|wv|ape|dsf)$/i

export function describeJob(job: DownloadJob): string {
  const tracks = job.files.filter((f) => AUDIO_FILE.test(f.name))
  const done = tracks.filter((f) => f.status === "done").length
  const active = job.files.find((f) => !["waiting", "done", "failed", "cancelled"].includes(f.status))
  switch (job.status) {
    case "ready":
      return job.review === "checking" || job.review === "waiting"
        ? "All files arrived. Checking them now"
        : `All ${plural(job.files.length, "file")} arrived. Ready for review`
    case "cancelled":
      return "Stopped. Resume to carry on where it left off"
    case "imported":
      return "Imported into your library"
    case "failed": {
      if (job.error) return job.error
      const failed = job.files.filter((f) => f.status === "failed")
      return `${plural(failed.length, "file")} couldn't be downloaded${failed[0]?.error ? `: ${failed[0].error}` : ""}`
    }
    case "downloading":
      return `Downloading track ${Math.min(done + 1, tracks.length)} of ${tracks.length} from ${job.username}`
    case "queued":
      if (job.waiting_for_slot) {
        return job.waiting_for_slot === 1
          ? "Next to start when another download finishes"
          : `Waiting for other downloads to finish, number ${job.waiting_for_slot} in line`
      }
      return describeWaiting(job.username, active)
  }
}

function describeWaiting(username: string, file: JobFile | undefined): string {
  if (!file || file.status === "connecting" || file.status === "waiting") return `Connecting to ${username}`
  if (file.status === "queued") {
    return file.place_in_queue
      ? `Waiting in ${username}'s queue, number ${file.place_in_queue}`
      : `Waiting in ${username}'s queue`
  }
  return `${username} is about to start sending`
}

/** Clear every finished or every failed download, or pause everything running: all of yours, or anyone's if you may. */
export function useBulkDownloads() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: async (action: "clear-finished" | "clear-failed" | "pause-all"): Promise<BulkResult> => {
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
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["downloads"] })
      void client.invalidateQueries({ queryKey: ["hunts"] })
    },
  })
}
