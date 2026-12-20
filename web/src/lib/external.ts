import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { type DownloadJob, type Me, toApiError } from "@/lib/api"
import { placeholderJob, withJob } from "@/lib/downloads"
import { type OptimisticStart, useOptimisticStart } from "@/lib/optimistic"
import { useMe } from "@/lib/session"

/** A program delune may run to fetch a link, for sources it has no downloader for. */
export type ExternalSource = { enabled: boolean; program: string; arguments: string[] }

export type FetchRequest = { url: string; title: string; artist: string | null }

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
    mutationFn: (settings: ExternalSource) => call<ExternalSource>("PUT", "/external", settings),
    onSuccess: (next) => client.setQueryData(["external"], next),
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
