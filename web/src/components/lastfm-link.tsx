import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { LoaderCircle } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { errorText, toApiError } from "@/lib/api"
import { toast } from "@/lib/toast"

/** `GET /api/v1/session/lastfm` (server: lastfm/mod.rs). */
export type LastfmAccount = { enabled: boolean; username: string | null }
type LastfmConnect = { url: string; state: string }

const KEY = ["session", "lastfm"]
const BASE = "/api/v1/session/lastfm"
/** How often to ask whether Last.fm approved, and for how long. */
const POLL_MS = 2000
const GIVE_UP_MS = 10 * 60 * 1000

async function call<T>(method: "GET" | "POST" | "DELETE", path: string, body?: unknown): Promise<{ status: number; data: T }> {
  const res = await fetch(`${BASE}${path}`, {
    method,
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!res.ok) throw await toApiError(res)
  return { status: res.status, data: (await res.json()) as T }
}

/** Last.fm as one flat row: Connect opens last.fm to approve delune; linked shows the account and Disconnect. */
export function LastfmLink() {
  const client = useQueryClient()
  const account = useQuery({
    queryKey: KEY,
    queryFn: async () => (await call<LastfmAccount>("GET", "")).data,
  })
  const [waiting, setWaiting] = useState<string | null>(null)

  useEffect(() => {
    if (!waiting) return
    let stopped = false
    let timer = 0
    const started = Date.now()
    const ask = async () => {
      if (stopped) return
      try {
        const { status, data } = await call<LastfmAccount>("POST", "/finish", { state: waiting })
        if (stopped) return
        if (status === 200) {
          client.setQueryData(KEY, data)
          setWaiting(null)
          return
        }
      } catch (e) {
        if (!stopped) {
          toast(errorText(e), "error")
          setWaiting(null)
        }
        return
      }
      if (Date.now() - started > GIVE_UP_MS) setWaiting(null)
      else timer = window.setTimeout(ask, POLL_MS)
    }
    timer = window.setTimeout(ask, POLL_MS)
    return () => {
      stopped = true
      window.clearTimeout(timer)
    }
  }, [waiting, client])

  const connect = useMutation({
    mutationFn: async () => {
      // Opened straight from the click so it isn't blocked, then pointed at last.fm.
      const tab = window.open("about:blank", "_blank")
      try {
        const { data } = await call<LastfmConnect>("POST", "/connect")
        if (tab) {
          tab.opener = null
          tab.location.href = data.url
        } else {
          window.location.assign(data.url)
        }
        return data.state
      } catch (e) {
        tab?.close()
        throw e
      }
    },
    onSuccess: setWaiting,
    onError: (e) => toast(errorText(e), "error"),
  })
  const disconnect = useMutation({
    mutationFn: async () => (await call<LastfmAccount>("DELETE", "")).data,
    onSuccess: (data) => client.setQueryData(KEY, data),
  })
  if (!account.data?.enabled) return null

  const linked = account.data.username
  const busy = connect.isPending || waiting !== null
  return (
    <div className="flex items-center gap-3 border-b px-1 py-3">
      <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-brand-lastfm type-caption font-semibold text-white">
        fm
      </span>
      <span className="min-w-0 flex-1">
        <span className="block type-body">Last.fm</span>
        {linked && <span className="block truncate type-footnote text-muted-foreground">{linked}</span>}
      </span>
      {linked ? (
        <Button variant="outline" size="sm" onClick={() => disconnect.mutate()} disabled={disconnect.isPending}>
          Disconnect
        </Button>
      ) : (
        <Button size="sm" onClick={() => connect.mutate()} disabled={connect.isPending}>
          {busy && <LoaderCircle className="animate-spin" />}
          Connect
        </Button>
      )}
    </div>
  )
}
