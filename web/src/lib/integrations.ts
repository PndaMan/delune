import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useCallback } from "react"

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
  if (i.state === "connected") {
    if (!i.account) return "Connected"
    const parts = [`Connected as ${i.account.account}`]
    if (i.account.plan) parts.push(i.account.plan)
    if (i.account.lossless === true) parts.push("lossless")
    if (i.account.lossless === false) parts.push("lossless not on this plan")
    return parts.join(" · ")
  }
  if (!i.credential_set) return "Not connected"
  // Saved but not connected: a check has run and gone wrong, or none has run yet.
  return i.checked_at !== null || i.last_error ? "Check failed" : "Not checked yet"
}

/** Whether the on/off switch can be used: there's a login, and it doesn't need reconnecting. */
export const switchUsable = (i: Integration) => i.credential_set && i.state !== "needs-reconnect"

/**
 * What a row says under the service's name: its state line and tone, at most one note, and the
 * last check's or fetch's error, shown in red whatever the state. Needing reconnecting keeps the
 * admin's switch (greyed, see `switchUsable`): hunts skip the service until it's reconnected.
 */
export function rowStatus(i: Integration): {
  line: string
  tone: "ok" | "bad" | "muted"
  note: string | null
  error: string | null
} {
  const line = stateLine(i)
  const error = i.last_error
  if (i.state === "needs-reconnect") {
    const note = i.enabled ? "On, but hunts skip it until it's reconnected." : null
    return { line, tone: "bad", note, error }
  }
  if (i.state === "connected") {
    const note = i.enabled ? null : "Off. Hunts skip it."
    return { line, tone: "ok", note, error }
  }
  const failed = line === "Check failed"
  // Switched on, but not until its login checks out.
  const note = i.enabled && i.credential_set ? "On, but hunts skip it until its check passes." : null
  return { line, tone: failed ? "bad" : "muted", note, error }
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

/**
 * What a "Sign in with …" box shows: nothing until this box started one, then the latest answer.
 * The poll's cache can still hold an earlier sign-in's "Signed in." when the box opens again.
 */
export function signInStatus(
  started: boolean,
  polled: IntegrationLogin | undefined,
  answered: IntegrationLogin | undefined,
): IntegrationLogin | undefined {
  return started ? (polled ?? answered) : undefined
}

/** Forget `provider`'s last sign-in answer, so a box opened later starts clean. */
export function useForgetLogin(provider: Provider) {
  const client = useQueryClient()
  return useCallback(
    () => client.removeQueries({ queryKey: ["integrations", "login", provider], exact: true }),
    [client, provider],
  )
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
