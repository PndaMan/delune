import { useQueryClient } from "@tanstack/react-query"
import { BellRing, Check, LoaderCircle, Smartphone, Trash2, X } from "lucide-react"
import { useState } from "react"

import { ErrorState, LoadingState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import {
  type AlertSettings,
  isStandalone,
  KIND_LABELS,
  pushSupported,
  subscribeThisDevice,
  thisDeviceId,
  unsubscribeDevice,
  useAlertSettings,
  useSaveAlertSettings,
  useSetWeeklyDigest,
  useTestAlerts,
  useWeeklyDigest,
} from "@/lib/alerts"
import { formatAgo } from "@/lib/format"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { errorText } from "@/lib/api"

/** Where your notifications go besides delune: this phone or browser, ntfy, Discord. */
export function AlertsPanel() {
  const settings = useAlertSettings()
  if (settings.isPending) {
    return <LoadingState className="py-10" />
  }
  if (!settings.data) return <ErrorState error={settings.error} retry={() => void settings.refetch()} className="py-10" />
  // Keyed so the form starts from what's saved.
  return <Form key={`${settings.data.ntfy}|${settings.data.discord}`} settings={settings.data} />
}

function Form({ settings }: { settings: AlertSettings }) {
  const client = useQueryClient()
  const me = useMe()
  const save = useSaveAlertSettings()
  const test = useTestAlerts()
  const digest = useWeeklyDigest()
  const setDigest = useSetWeeklyDigest()
  const [ntfy, setNtfy] = useState(settings.ntfy ?? "")
  const [discord, setDiscord] = useState(settings.discord ?? "")
  const [busy, setBusy] = useState(false)
  const [pushError, setPushError] = useState<string | null>(null)
  const here = thisDeviceId()
  const onThisDevice = !!here && settings.devices.some((d) => d.id === here)
  const setSettings = (next: AlertSettings) => client.setQueryData(["notifications", "settings"], next)

  const persist = (change: Partial<{ ntfy: string; discord: string; muted: typeof settings.muted }>) =>
    save.mutate({
      ntfy: (change.ntfy ?? ntfy) || null,
      discord: (change.discord ?? discord) || null,
      muted: change.muted ?? settings.muted,
    })

  const togglePush = async (on: boolean) => {
    setBusy(true)
    setPushError(null)
    try {
      if (on) {
        if (!settings.push_key) throw new Error("This server can't send push notifications.")
        setSettings(await subscribeThisDevice(settings.push_key))
      } else if (here) {
        setSettings(await unsubscribeDevice(here))
      }
    } catch (e) {
      setPushError(errorText(e))
    } finally {
      setBusy(false)
    }
  }

  const iphone = /iPhone|iPad/.test(navigator.userAgent)
  const dirty = ntfy !== (settings.ntfy ?? "") || discord !== (settings.discord ?? "")

  return (
    <div className="divide-y">
      <section className="py-group">
        <div className="flex items-center gap-4">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary text-muted-foreground">
            <Smartphone className="size-5" />
          </span>
          <div className="min-w-0 flex-1">
            <p className="type-body font-medium">Notifications on this device</p>
            <p className="mt-0.5 type-footnote text-muted-foreground">
              {pushSupported()
                ? "Hear about finished downloads even when delune isn't open."
                : iphone && !isStandalone()
                  ? "On iPhone, add delune to your home screen (Share → Add to Home Screen), then open it from there."
                  : "This browser can't show push notifications."}
            </p>
          </div>
          {busy ? (
            <LoaderCircle className="size-5 animate-spin text-muted-foreground" />
          ) : (
            <Switch
              checked={onThisDevice}
              disabled={!pushSupported()}
              onCheckedChange={(on) => void togglePush(on)}
              aria-label="Notifications on this device"
            />
          )}
        </div>
        {pushError && <p className="mt-2 type-footnote text-destructive">{pushError}</p>}
        {settings.devices.length > 0 && (
          <ul className="mt-4 space-y-1">
            {settings.devices.map((device) => (
              <li key={device.id} className="flex items-center gap-3 rounded-lg py-2 type-body">
                <BellRing className="size-4 text-muted-foreground" />
                <span className="min-w-0 flex-1 truncate">
                  {device.label}
                  {device.id === here && <span className="text-muted-foreground">, this one</span>}
                </span>
                <span className="type-footnote text-muted-foreground">added {formatAgo(device.added_at)}</span>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={`Stop notifications on ${device.label}`}
                  className="text-muted-foreground"
                  onClick={async () => setSettings(await unsubscribeDevice(device.id))}
                >
                  <Trash2 />
                </Button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-4 py-group">
        <div>
          <p className="type-body font-medium">Elsewhere</p>
          <p className="mt-0.5 type-footnote text-muted-foreground">
            Send them to an ntfy topic (the ntfy app on any phone), or a Discord channel's webhook.
          </p>
        </div>
        <label className="block">
          <span className="type-footnote text-muted-foreground">ntfy topic</span>
          <input
            value={ntfy}
            onChange={(e) => setNtfy(e.target.value)}
            placeholder={me.permissions.settings ? "https://ntfy.sh/your-topic or http://ntfy.home/…" : "https://ntfy.sh/your-topic"}
            className="mt-1 h-10 pointer-coarse:h-11 w-full rounded-lg border bg-background/50 px-3 type-body outline-none focus-visible:border-ring"
            inputMode="url"
            autoComplete="off"
          />
        </label>
        {settings.ntfy && (
          <label className="flex cursor-pointer items-center justify-between gap-3">
            <span className="type-body">Open in the app</span>
            <Switch
              checked={settings.app_links}
              onCheckedChange={(app_links) =>
                save.mutate({ ntfy: settings.ntfy, discord: settings.discord, muted: settings.muted, app_links })
              }
            />
          </label>
        )}
        <label className="block">
          <span className="type-footnote text-muted-foreground">Discord webhook</span>
          <input
            value={discord}
            onChange={(e) => setDiscord(e.target.value)}
            placeholder="https://discord.com/api/webhooks/…"
            className="mt-1 h-10 pointer-coarse:h-11 w-full rounded-lg border bg-background/50 px-3 type-body outline-none focus-visible:border-ring"
            inputMode="url"
            autoComplete="off"
          />
        </label>
        {save.isError && <p className="type-footnote text-destructive">{errorText(save.error)}</p>}
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => persist({})} disabled={!dirty || save.isPending}>
            {save.isPending ? <LoaderCircle className="animate-spin" /> : null} Save
          </Button>
          <Button variant="outline" onClick={() => test.mutate()} disabled={test.isPending || dirty}>
            {test.isPending ? <LoaderCircle className="animate-spin" /> : null} Send a test
          </Button>
        </div>
        {test.data && (
          <ul className="space-y-1 type-body">
            {test.data.length === 0 && (
              <li className="text-muted-foreground">Nothing to send to yet: turn one of these on first.</li>
            )}
            {test.data.map((r) => (
              <li key={r.channel} className={cn("flex items-center gap-2", r.ok ? "text-q-lossless" : "text-destructive")}>
                {r.ok ? <Check className="size-4" /> : <X className="size-4" />}
                <span className="text-foreground">{r.channel}</span>
                <span>{r.message}</span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="py-group">
        <p className="type-body font-medium">What to send</p>
        <p className="mt-0.5 type-footnote text-muted-foreground">Everything still shows in delune's bell.</p>
        <ul className="mt-3 space-y-2">
          {digest.data && (
            <li className="flex items-center justify-between gap-3 pb-2">
              <span className="type-body">Weekly digest</span>
              <Switch
                checked={digest.data.weekly}
                onCheckedChange={(weekly) => setDigest.mutate(weekly)}
                aria-label="Weekly digest"
              />
            </li>
          )}
          {KIND_LABELS.filter(([kind]) => kind !== "request-new" || me.permissions.approve).map(([kind, label]) => {
            const on = !settings.muted.includes(kind)
            return (
              <li key={kind} className="flex items-center justify-between gap-3">
                <span className="type-body">{label}</span>
                <Switch
                  checked={on}
                  onCheckedChange={(next) =>
                    persist({ muted: next ? settings.muted.filter((k) => k !== kind) : [...settings.muted, kind] })
                  }
                  aria-label={label}
                />
              </li>
            )
          })}
        </ul>
        {setDigest.isError && <p className="mt-2 type-footnote text-destructive">{errorText(setDigest.error)}</p>}
      </section>
    </div>
  )
}
