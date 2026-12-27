import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"

import { toApiError } from "@/lib/api"
import type {
  Hunt,
  Integration,
  IntegrationDownloader,
  IntegrationLogin,
  IntegrationUpdate,
  Provider,
} from "@/lib/api.generated"

export type { Integration, IntegrationDownloader, IntegrationLogin, IntegrationUpdate }

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<T>
}

/** Where to find the login each service needs, said plainly (iOS: IntegrationHelp). */
export const HOW_TO: Partial<Record<Provider, string>> = {
  deezer:
    "Sign in at deezer.com in a browser, open the developer tools, then Storage (or Application) → Cookies → deezer.com, and copy the value of arl.",
  qobuz:
    "Sign in at play.qobuz.com, open the developer tools, then Storage (or Application) → Local storage, open localuser, and paste its id and token as id:token.",
  tidal:
    "Sign in with Tidal opens Tidal's page with a code to enter. You can also paste a login your downloader gave you.",
  "youtube-music":
    "Sign in at music.youtube.com, export its cookies with a cookies.txt browser extension, and paste the whole file.",
}

/** A service's state, in a line: "Connected as X · Premium · lossless" (iOS: IntegrationRows). */
export function stateLine(i: Integration): string {
  if (i.state === "needs-reconnect") return "Needs reconnecting"
  if (i.state !== "connected" || !i.account) return i.credential_set ? "Not checked yet" : "Not connected"
  const parts = [`Connected as ${i.account.account}`]
  if (i.account.plan) parts.push(i.account.plan)
  if (i.account.lossless === true) parts.push("lossless")
  if (i.account.lossless === false) parts.push("lossless not on this plan")
  return parts.join(" · ")
}

/**
 * What a row says under the service's name: its state line, its tone, and at most one more line.
 * Needing reconnecting is said once (the server's reason would repeat it); a connected service an
 * admin switched off says hunts skip it.
 */
export function rowStatus(i: Integration): { line: string; tone: "ok" | "bad" | "muted"; note: string | null } {
  const line = stateLine(i)
  if (i.state === "needs-reconnect") return { line, tone: "bad", note: null }
  if (i.state === "connected") return { line, tone: "ok", note: i.enabled ? null : "Off. Hunts skip it." }
  return { line, tone: "muted", note: i.last_error }
}

/** The order with `provider` moved `by` places (−1 up, 1 down), staying in bounds. */
export function moved(order: readonly Provider[], provider: Provider, by: -1 | 1): Provider[] {
  const next = [...order]
  const at = next.indexOf(provider)
  const to = at + by
  if (at < 0 || to < 0 || to >= next.length) return next
  ;[next[at], next[to]] = [next[to], next[at]]
  return next
}

/** Arguments typed one per line, blank lines dropped. */
export const argsFrom = (text: string) =>
  text
    .split("\n")
    .map((a) => a.trim())
    .filter((a) => a !== "")

export function useIntegrations(enabled: boolean) {
  return useQuery({
    queryKey: ["integrations"],
    enabled,
    queryFn: () => call<Integration[]>("GET", "/integrations"),
  })
}

/** Keep one service's answer in the list, and refresh what follows from it. */
function useKeep() {
  const client = useQueryClient()
  return (next: Integration) => {
    client.setQueryData<Integration[]>(["integrations"], (list) =>
      list?.map((i) => (i.provider === next.provider ? next : i)),
    )
    void client.invalidateQueries({ queryKey: ["sources"] })
    void client.invalidateQueries({ queryKey: ["session"] })
  }
}

export function useSaveIntegration() {
  const keep = useKeep()
  return useMutation({
    // Each screen shows its own error, once, inline.
    meta: { quiet: true },
    mutationFn: ({ provider, update }: { provider: Provider; update: Partial<IntegrationUpdate> }) =>
      call<Integration>("PUT", `/integrations/${provider}`, update),
    onSuccess: keep,
  })
}

export function useCheckIntegration() {
  const keep = useKeep()
  return useMutation({
    // Each screen shows its own error, once, inline.
    meta: { quiet: true },
    mutationFn: (provider: Provider) => call<Integration>("POST", `/integrations/${provider}/check`),
    onSuccess: keep,
  })
}

export function useDisconnectIntegration() {
  const keep = useKeep()
  return useMutation({
    // Each screen shows its own error, once, inline.
    meta: { quiet: true },
    mutationFn: (provider: Provider) => call<Integration>("DELETE", `/integrations/${provider}/credential`),
    onSuccess: keep,
  })
}

export function useOrderIntegrations() {
  const client = useQueryClient()
  return useMutation({
    // Each screen shows its own error, once, inline.
    meta: { quiet: true },
    mutationFn: (order: Provider[]) => call<Integration[]>("PUT", "/integrations/order", { order }),
    onSuccess: (list) => {
      client.setQueryData(["integrations"], list)
      void client.invalidateQueries({ queryKey: ["sources"] })
      void client.invalidateQueries({ queryKey: ["session"] })
    },
  })
}

/** "Sign in with …": start it, then poll while it waits for the person. */
export function useStartLogin() {
  const client = useQueryClient()
  return useMutation({
    // Each screen shows its own error, once, inline.
    meta: { quiet: true },
    mutationFn: (provider: Provider) => call<IntegrationLogin>("POST", `/integrations/${provider}/login`),
    onSuccess: (login, provider) => client.setQueryData(["integrations", "login", provider], login),
  })
}

export function useLogin(provider: Provider, watching: boolean) {
  const client = useQueryClient()
  return useQuery({
    queryKey: ["integrations", "login", provider],
    enabled: watching,
    queryFn: async () => {
      const login = await call<IntegrationLogin>("GET", `/integrations/${provider}/login`)
      if (login.state === "done") void client.invalidateQueries({ queryKey: ["integrations"], exact: true })
      return login
    },
    refetchInterval: (query) => (query.state.data?.state === "waiting" ? 1500 : false),
  })
}

/** "Fetch with Deezer" for a hunt waiting on Soulseek. */
export function useFetchWithIntegration() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ hunt, provider }: { hunt: Hunt; provider: Provider }) =>
      call<Hunt>("POST", `/hunts/${encodeURIComponent(hunt.id)}/integrations/${provider}`),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["hunts"] })
      void client.invalidateQueries({ queryKey: ["downloads"] })
    },
  })
}
