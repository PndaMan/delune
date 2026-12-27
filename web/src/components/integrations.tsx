import { ArrowDown, ArrowUp, ExternalLink, Lock } from "lucide-react"
import { useEffect, useState } from "react"

import { SectionError } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { SkeletonRows } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import { Switch } from "@/components/ui/switch"
import { errorText } from "@/lib/api"
import {
  argsFrom,
  HOW_TO,
  type Integration,
  moved,
  rowStatus,
  signInStatus,
  switchUsable,
  useCheckIntegration,
  useDisconnectIntegration,
  useForgetLogin,
  useIntegrations,
  useLogin,
  useOrderIntegrations,
  useSaveIntegration,
  useStartLogin,
} from "@/lib/integrations"
import { cn } from "@/lib/utils"

/**
 * Settings → Integrations: Soulseek first, locked, then each streaming service in the order hunts
 * try them. A service is used once it's switched on and its login checks out; delune itself only
 * keeps the login sealed and hands it to the downloader program (iOS: IntegrationsView).
 */
export function IntegrationsPanel() {
  const list = useIntegrations(true)
  const order = useOrderIntegrations()
  if (list.isError) return <SectionError error={list.error} retry={() => void list.refetch()} />
  if (!list.data) return <SkeletonRows count={5} art="none" className="border-y" />
  const providers = list.data.map((i) => i.provider)

  return (
    <div>
      <ol className="divide-y border-y">
        <li className="flex min-h-hit items-center gap-4 px-1 py-3">
          <span className="w-5 type-body tabular-nums">1</span>
          <span className="flex-1 type-body">Soulseek</span>
          <span className="flex items-center gap-2 type-footnote text-q-lossless">
            <Lock className="size-3.5" /> Always searched first
          </span>
        </li>
        {list.data.map((integration, index) => (
          <IntegrationRow
            key={integration.provider}
            integration={integration}
            first={index === 0}
            last={index === list.data.length - 1}
            busy={order.isPending}
            move={(by) => order.mutate(moved(providers, integration.provider, by))}
          />
        ))}
      </ol>
      {order.isError && <p className="mt-3 type-detail text-destructive">{errorText(order.error)}</p>}
      <DownloaderSettings integrations={list.data} />
    </div>
  )
}

function IntegrationRow({
  integration: i,
  first,
  last,
  busy,
  move,
}: {
  integration: Integration
  first: boolean
  last: boolean
  busy: boolean
  move: (by: -1 | 1) => void
}) {
  const save = useSaveIntegration()
  const check = useCheckIntegration()
  const disconnect = useDisconnectIntegration()
  const [connecting, setConnecting] = useState(false)
  const pending = save.isPending || check.isPending || disconnect.isPending
  const error = save.error ?? check.error ?? disconnect.error
  const status = rowStatus(i)
  const tone =
    status.tone === "ok" ? "text-q-lossless" : status.tone === "bad" ? "text-destructive" : "text-muted-foreground"
  const reconnect = i.state === "needs-reconnect"

  return (
    <li className="px-1 py-3">
      <div className="flex min-h-hit items-center gap-3">
        <span className={cn("w-5 type-body tabular-nums", i.in_use ? "text-foreground" : "text-tertiary-foreground")}>
          {i.position + 1}
        </span>
        <div className="min-w-0 flex-1">
          <p className={cn("type-body", !i.enabled && "text-muted-foreground")}>{i.name}</p>
          <p className={cn("type-footnote break-words", tone)}>{status.line}</p>
          {status.note && <p className="type-footnote break-words text-muted-foreground">{status.note}</p>}
          {status.error && <p className="type-footnote break-words text-destructive">{status.error}</p>}
        </div>
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Move ${i.name} up`}
          disabled={first || busy}
          onClick={() => move(-1)}
        >
          <ArrowUp />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Move ${i.name} down`}
          disabled={last || busy}
          onClick={() => move(1)}
        >
          <ArrowDown />
        </Button>
        <Switch
          aria-label={`Use ${i.name}`}
          checked={i.enabled}
          disabled={save.isPending || !switchUsable(i)}
          onCheckedChange={(enabled) => save.mutate({ provider: i.provider, update: { enabled } })}
        />
      </div>

      <div className="mt-2 flex flex-wrap items-center gap-2 pl-8">
        {i.credential_set && !reconnect && (
          <Button variant="outline" size="sm" disabled={pending} onClick={() => check.mutate(i.provider)}>
            {check.isPending && <Spinner />} Check
          </Button>
        )}
        {!connecting && (
          <Button
            variant={reconnect ? "default" : "outline"}
            size="sm"
            disabled={pending}
            onClick={() => setConnecting(true)}
          >
            {i.credential_set ? "Reconnect" : "Connect"}
          </Button>
        )}
        {i.credential_set && (
          <Button variant="ghost" size="sm" disabled={pending} onClick={() => disconnect.mutate(i.provider)}>
            {disconnect.isPending && <Spinner />} Disconnect
          </Button>
        )}
        {i.used_today > 0 && (
          <span className="type-footnote text-muted-foreground tabular-nums">
            {i.used_today} of {i.per_day} today
          </span>
        )}
      </div>

      {error && <p className="mt-2 pl-8 type-detail text-destructive">{errorText(error)}</p>}

      {connecting && <Connect integration={i} done={() => setConnecting(false)} />}
    </li>
  )
}

/** The paste field with "How to get this", or "Sign in with Tidal" with its link and code. */
function Connect({ integration: i, done }: { integration: Integration; done: () => void }) {
  const save = useSaveIntegration()
  const start = useStartLogin()
  const [value, setValue] = useState("")
  const [pasting, setPasting] = useState(i.credential_kind !== "sign-in")
  const login = useLogin(i.provider, start.isSuccess)
  const status = signInStatus(start.isSuccess, login.data, start.data)
  const forget = useForgetLogin(i.provider)
  // Closing the box forgets this sign-in's answer, so the next one starts clean.
  useEffect(() => forget, [forget])
  const submit = () =>
    save.mutate(
      { provider: i.provider, update: { credential: value } },
      {
        onSuccess: () => {
          setValue("")
          done()
        },
      },
    )
  const field = `${i.name} login`

  return (
    <div className="mt-3 space-y-3 ml-8 rounded-lg border bg-card p-3">
      {i.credential_kind === "sign-in" && (
        <div className="space-y-2">
          <Button onClick={() => start.mutate(i.provider)} disabled={start.isPending || status?.state === "waiting"}>
            {(start.isPending || status?.state === "waiting") && <Spinner />} Sign in with {i.name}
          </Button>
          {status?.state === "waiting" && status.open && (
            <div className="space-y-1">
              <p className="type-body">
                Open{" "}
                <a href={status.open} target="_blank" rel="noreferrer" className="text-primary underline">
                  {new URL(status.open).host} <ExternalLink className="inline size-3.5" />
                </a>{" "}
                and enter this code:
              </p>
              <p className="font-mono type-title tracking-widest" aria-label="Sign-in code">
                {status.code}
              </p>
              <p className="type-footnote text-muted-foreground">Waiting for {i.name}…</p>
            </div>
          )}
          {status?.state === "done" && <p className="type-detail text-q-lossless">Signed in.</p>}
          {status?.state === "failed" && <p className="type-detail text-destructive">{status.error}</p>}
          {start.isError && <p className="type-detail text-destructive">{errorText(start.error)}</p>}
          {!pasting && (
            <Button variant="ghost" size="sm" onClick={() => setPasting(true)}>
              Paste a login instead
            </Button>
          )}
        </div>
      )}

      {pasting && (
        <form
          className="space-y-2"
          onSubmit={(e) => {
            e.preventDefault()
            if (value.trim()) submit()
          }}
        >
          {i.credential_kind === "lines" ? (
            <textarea
              aria-label={field}
              rows={5}
              value={value}
              onChange={(e) => setValue(e.target.value)}
              placeholder="Paste cookies.txt here"
              spellCheck={false}
              className="w-full rounded-lg border bg-background/50 px-3 py-2 font-mono type-detail outline-none focus:border-primary/50"
            />
          ) : (
            <Input
              type="password"
              aria-label={field}
              autoComplete="off"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              placeholder={i.provider === "qobuz" ? "id:token" : "Paste it here"}
              spellCheck={false}
              className="h-9"
            />
          )}
          <div className="flex flex-wrap items-center gap-2">
            <Button type="submit" size="sm" disabled={!value.trim() || save.isPending}>
              {save.isPending && <Spinner />} Connect
            </Button>
            <Button type="button" variant="ghost" size="sm" onClick={done} disabled={save.isPending}>
              Cancel
            </Button>
          </div>
          {save.isError && <p className="type-detail text-destructive">{errorText(save.error)}</p>}
        </form>
      )}

      {HOW_TO[i.provider] && (
        <details className="type-footnote text-muted-foreground">
          <summary className="cursor-pointer rounded outline-none focus-visible:ring-2 focus-visible:ring-ring">
            How to get this
          </summary>
          <p className="mt-1 max-w-[62ch]">{HOW_TO[i.provider]}</p>
        </details>
      )}
    </div>
  )
}

/**
 * The downloader program, its arguments and the daily limit for every service, in one disclosure
 * at the bottom: most never need it.
 */
function DownloaderSettings({ integrations }: { integrations: Integration[] }) {
  return (
    <details className="mt-6">
      <summary className="cursor-pointer rounded px-1 py-3 type-body text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring">
        Downloader
      </summary>
      <p className="mt-1 px-1 type-footnote text-muted-foreground">
        One argument per line. The login is never an argument: the program gets it as DELUNE_CREDENTIAL.
      </p>
      <div className="mt-3 divide-y border-y">
        {integrations.map((i) => (
          <Downloader key={i.provider} integration={i} />
        ))}
      </div>
    </details>
  )
}

type Draft = { program: string; perDay: number; check: string; fetch: string; login: string }

const fromServer = (i: Integration): Draft => ({
  program: i.program,
  perDay: i.per_day,
  check: i.args.check.join("\n"),
  fetch: i.args.fetch.join("\n"),
  login: i.args.login.join("\n"),
})

/** One service's downloader settings. Shows the server's values until edited, and again once saved. */
function Downloader({ integration: i }: { integration: Integration }) {
  const save = useSaveIntegration()
  const [draft, setDraft] = useState<Draft | null>(null)
  const fields = draft ?? fromServer(i)
  const edit = (change: Partial<Draft>) => setDraft({ ...fields, ...change })
  const submit = () =>
    save.mutate(
      {
        provider: i.provider,
        update: {
          program: fields.program,
          per_day: fields.perDay,
          args: { check: argsFrom(fields.check), fetch: argsFrom(fields.fetch), login: argsFrom(fields.login) },
        },
      },
      { onSuccess: () => setDraft(null) },
    )
  const area =
    "w-full rounded-lg border bg-background/50 px-3 py-2 font-mono type-detail outline-none focus:border-primary/50"

  return (
    <section className="space-y-3 px-1 py-4" aria-label={`${i.name} downloader`}>
      <h3 className="type-body">{i.name}</h3>
      <Field label="Program">
        <Input
          aria-label={`${i.name} downloader program`}
          value={fields.program}
          onChange={(e) => edit({ program: e.target.value })}
          spellCheck={false}
          className="h-9 font-mono"
        />
      </Field>
      <Field label="Fetches a day">
        <Input
          type="number"
          inputMode="numeric"
          aria-label={`${i.name} fetches a day`}
          min={0}
          max={200}
          value={fields.perDay}
          onChange={(e) => edit({ perDay: Math.max(0, Math.min(200, Number(e.target.value) || 0)) })}
          className="h-9 w-24"
        />
      </Field>
      <Field label="Check">
        <textarea
          aria-label={`${i.name} check arguments`}
          rows={2}
          value={fields.check}
          onChange={(e) => edit({ check: e.target.value })}
          spellCheck={false}
          className={area}
        />
      </Field>
      <Field label="Fetch">
        <textarea
          aria-label={`${i.name} fetch arguments`}
          rows={6}
          value={fields.fetch}
          onChange={(e) => edit({ fetch: e.target.value })}
          spellCheck={false}
          className={area}
        />
      </Field>
      {(i.credential_kind === "sign-in" || i.args.login.length > 0) && (
        <Field label="Sign in">
          <textarea
            aria-label={`${i.name} sign-in arguments`}
            rows={2}
            value={fields.login}
            onChange={(e) => edit({ login: e.target.value })}
            spellCheck={false}
            className={area}
          />
        </Field>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" onClick={submit} disabled={save.isPending || !draft}>
          {save.isPending && <Spinner />} Save
        </Button>
        {draft && (
          <Button size="sm" variant="ghost" onClick={() => setDraft(null)} disabled={save.isPending}>
            Undo changes
          </Button>
        )}
        {save.isError && <p className="type-detail text-destructive">{errorText(save.error)}</p>}
      </div>
    </section>
  )
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="flex flex-col gap-1">
      <span className="type-footnote text-muted-foreground">{label}</span>
      {children}
    </label>
  )
}
