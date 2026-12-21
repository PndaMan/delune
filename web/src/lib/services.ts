import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type { ServiceState, ServiceStatus } from "@/lib/api.generated"

export type { ServiceState, ServiceStatus }

const KEY = ["services"]

async function call<T>(method: string, path: string): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: { accept: "application/json" },
  })
  if (!res.ok) throw await toApiError(res)
  return (await res.json()) as T
}

/** Each outside service, as the server last found it. */
export function useServices() {
  return useQuery({
    queryKey: KEY,
    queryFn: () => call<ServiceStatus[]>("GET", "/services"),
    refetchInterval: 60_000,
  })
}

/** Check one service now; what it finds replaces the row. */
export function useTestService() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: (id: string) => call<ServiceStatus>("POST", `/services/${encodeURIComponent(id)}/test`),
    onSuccess: (tested) =>
      client.setQueryData<ServiceStatus[]>(KEY, (all) => all?.map((s) => (s.id === tested.id ? tested : s))),
  })
}

/** The line under a row: what a test just found, or why it's failing. Nothing when it's fine. */
export function serviceLine(service: ServiceStatus, tested: ServiceStatus | undefined, ago: (at: number) => string) {
  if (tested) return tested.reason ?? null
  if (service.state !== "failing") return null
  const when = service.checked_at ? `, ${ago(service.checked_at)}` : ""
  return `${service.reason ?? "Not working"}${when}`
}
