import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { type DownloadJob, type Me, toApiError } from "@/lib/api"
import { placeholderJob, withJob } from "@/lib/downloads"
import { type OptimisticStart, useOptimisticStart } from "@/lib/optimistic"
import { useMe } from "@/lib/session"

export type ExternalMode = "command" | "webhook"

/** An outside downloader delune may hand a link to. The secret never comes back; `secret_set` says there is one. */
export type ExternalSource = {
  enabled: boolean
  mode: ExternalMode
  program: string
  arguments: string[]
  check_arguments: string[]
  webhook_url: string
  secret_set: boolean
  /** What the apps call it: `custom_name`, or the program's file name, or the webhook's host. Never a path. */
  name: string
  custom_name: string
  /** Fetch an album with it, once, when a hunt finds no usable copy. */
  fallback: boolean
  fallback_per_day: number
}

/** What's saved. `secret`: null keeps the saved one, "" removes it. */
export type ExternalSourceUpdate = {
  enabled: boolean
  mode: ExternalMode
  program: string
  arguments: string[]
  check_arguments: string[]
  webhook_url: string
  secret: string | null
  name: string | null
  fallback: boolean
  /** null keeps the saved limit. */
  fallback_per_day: number | null
}

export type ExternalTest = { ok: boolean; line: string }

/** `deezer_track_id`: one song, whose own link the server makes (never its album's). */
export type FetchRequest = { url: string; title: string; artist: string | null; deezer_track_id?: number | null }

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<T>
}

export function useExternalSource(enabled: boolean) {
  return useQuery({
    queryKey: ["external"],
    enabled,
    queryFn: () => call<ExternalSource>("GET", "/external"),
  })
}

export function useSaveExternalSource() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: (settings: ExternalSourceUpdate) => call<ExternalSource>("PUT", "/external", settings),
    onSuccess: (next) => client.setQueryData(["external"], next),
  })
}

/** Try the saved downloader: one short line back. */
export function useTestExternalSource() {
  return useMutation({
    meta: { quiet: true },
    mutationFn: () => call<ExternalTest>("POST", "/external/test"),
  })
}

/** The link shows in Downloads, starting, the moment it's tapped. */
export const fetchWithCommandOptions = (
  me: Pick<Me, "username">,
): OptimisticStart<FetchRequest, DownloadJob, DownloadJob[]> => ({
  queryKey: ["downloads"],
  start: (request: FetchRequest) => call<DownloadJob>("POST", "/external/fetch", request),
  show: (request) =>
    withJob(
      placeholderJob(
        { username: "", folder: request.url, title: request.title, parent: request.artist, files: [] },
        me.username,
        `starting:fetch:${request.url}`,
      ),
    ),
  label: (request) => request.title,
  key: (request) => request.url,
})

export function useFetchWithCommand() {
  return useOptimisticStart(fetchWithCommandOptions(useMe()))
}
