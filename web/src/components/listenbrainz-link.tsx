import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { LoaderCircle } from "lucide-react"
import { useState } from "react"

import { Button } from "@/components/ui/button"
import { errorText, toApiError } from "@/lib/api"
import type { ListenBrainzAccount } from "@/lib/api.generated"
import { toast } from "@/lib/toast"

const KEY = ["session", "listenbrainz"]

async function send(method: "PUT" | "DELETE", body?: unknown): Promise<ListenBrainzAccount> {
  const res = await fetch("/api/v1/session/listenbrainz", {
    method,
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<ListenBrainzAccount>
}

/** ListenBrainz as one flat row: linked shows the account and Unlink; otherwise a token field and Link. */
export function ListenBrainzLink() {
  const client = useQueryClient()
  const account = useQuery({
    queryKey: KEY,
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/v1/session/listenbrainz", { signal })
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as ListenBrainzAccount
    },
  })
  const [token, setToken] = useState("")
  const saved = (data: ListenBrainzAccount) => {
    client.setQueryData(KEY, data)
    void client.invalidateQueries({ queryKey: ["explore"] })
  }
  const link = useMutation({
    mutationFn: (value: string) => send("PUT", { token: value }),
    onSuccess: (data) => {
      setToken("")
      saved(data)
    },
    onError: (e) => toast(errorText(e), "error"),
  })
  const unlink = useMutation({ mutationFn: () => send("DELETE"), onSuccess: saved })
  if (!account.data) return null

  const linked = account.data.username
  return (
    <div className="flex flex-wrap items-center gap-3 border-b py-3">
      <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-brand-listenbrainz type-caption font-semibold text-white">
        LB
      </span>
      {linked ? (
        <>
          <span className="min-w-0 flex-1">
            <span className="block type-body">ListenBrainz</span>
            <span className="block truncate type-footnote text-muted-foreground">{linked}</span>
          </span>
          <Button variant="outline" size="sm" onClick={() => unlink.mutate()} disabled={unlink.isPending}>
            Unlink
          </Button>
        </>
      ) : (
        <form
          className="flex min-w-0 flex-1 flex-wrap items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            if (token.trim()) link.mutate(token.trim())
          }}
        >
          <span className="type-body">ListenBrainz</span>
          <input
            value={token}
            onChange={(e) => setToken(e.target.value)}
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder="User token"
            aria-label="ListenBrainz user token"
            className="h-9 min-w-0 flex-1 basis-48 rounded-lg pointer-coarse:h-11 border bg-background/60 px-3 type-body outline-none focus:border-primary/50"
          />
          <a
            href="https://listenbrainz.org/settings/"
            target="_blank"
            rel="noreferrer"
            className="type-footnote text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
          >
            Find it
          </a>
          <Button type="submit" size="sm" disabled={!token.trim() || link.isPending}>
            {link.isPending && <LoaderCircle className="animate-spin" />}
            Link
          </Button>
        </form>
      )}
    </div>
  )
}
