import { useQueryClient } from "@tanstack/react-query"
import { BellRing, Check, Smartphone, Trash2, X } from "lucide-react"
import { useState } from "react"

import { ErrorState } from "@/components/empty-state"
import { CommitField, SavedTick, SaveError } from "@/components/save-state"
import { SkeletonRows } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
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
    return <SkeletonRows count={5} art="none" className="py-group" />
  }
  if (!settings.data) return <ErrorState error={settings.error} retry={() => void settings.refetch()} className="py-10" />
  return <Form settings={settings.data} />
}

function Form({ settings }: { settings: AlertSettings }) {
  const client = useQueryClient()
  const me = useMe()
  const save = useSaveAlertSettings()
  const test = useTestAlerts()
  const digest = useWeeklyDigest()
  const setDigest = useSetWeeklyDigest()
  const [field, setField] = useState<"ntfy" | "discord" | null>(null)
  const [busy, setBusy] = useState(false)
  const [pushError, setPushError] = useState<string | null>(null)
  const here = thisDeviceId()
  const onThisDevice = !!here && settings.devices.some((d) => d.id === here)
  const setSettings = (next: AlertSettings) => client.setQueryData(["notifications", "settings"], next)

  const persist = (change: Partial<{ ntfy: string; discord: string; muted: typeof settings.muted }>) =>
    save.save({
      ntfy: (change.ntfy ?? settings.ntfy ?? "") || null,
      discord: (change.discord ?? settings.discord ?? "") || null,
      muted: change.muted ?? settings.muted,
    })
  const commitField = (key: "ntfy" | "discord", value: string) => {
    setField(key)
    persist({ [key]: value })
  }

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

  return (
    <div className="divide-y">
      <section className="py-group">
        <div className="flex items-center gap-4">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary text-muted-foreground">
            <Smartphone className="size-5" />
          </span>
          <div className="min-w-0 flex-1">
            <p className="type-body font-medium">Notifications on this device</p>
            {!pushSupported() && (
              <p className="mt-0.5 type-footnote text-muted-foreground">
                {iphone && !isStandalone()
                  ? "On iPhone, add delune to your home screen (Share → Add to Home Screen), then open it from there."
                  : "This browser can't show push notifications."}
              </p>
            )}
          </div>
          {busy && <Spinner className="size-4 text-muted-foreground" />}
          <Switch
            checked={onThisDevice !== busy}
            disabled={!pushSupported() || busy}
            onCheckedChange={(on) => void togglePush(on)}
            aria-label="Notifications on this device"
          />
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
        <p className="type-body font-medium">Elsewhere</p>
        <label className="block">
          <span className="type-footnote text-muted-foreground">ntfy topic</span>
          <CommitField
            value={settings.ntfy ?? ""}
            onCommit={(value) => commitField("ntfy", value)}
            placeholder={me.permissions.settings ? "https://ntfy.sh/your-topic or http://ntfy.home/…" : "https://ntfy.sh/your-topic"}
            className="h-10 pointer-coarse:h-11 bg-background/50 type-body"
            wrapClassName="mt-1"
            inputMode="url"
            autoComplete="off"
            tick={<SavedTick at={field === "ntfy" ? save.savedAt : 0} pending={field === "ntfy" && save.pending} />}
          />
        </label>
        {settings.ntfy && (
          <label className="flex cursor-pointer items-center justify-between gap-3">
            <span className="type-body">Open in the app</span>
            <Switch
              checked={settings.app_links}
              onCheckedChange={(app_links) =>
                save.save({ ntfy: settings.ntfy, discord: settings.discord, muted: settings.muted, app_links })
              }
            />
          </label>
        )}
        <label className="block">
          <span className="type-footnote text-muted-foreground">Discord webhook</span>
          <CommitField
            value={settings.discord ?? ""}
            onCommit={(value) => commitField("discord", value)}
            placeholder="https://discord.com/api/webhooks/…"
            className="h-10 pointer-coarse:h-11 bg-background/50 type-body"
            wrapClassName="mt-1"
            inputMode="url"
            autoComplete="off"
            tick={<SavedTick at={field === "discord" ? save.savedAt : 0} pending={field === "discord" && save.pending} />}
          />
        </label>
        <SaveError error={save.error} retry={save.retry} />
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" onClick={() => test.mutate()} disabled={test.isPending || save.pending}>
            {test.isPending && <Spinner />} Send a test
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
        <SaveError
          error={setDigest.isError ? errorText(setDigest.error) : null}
          retry={() => setDigest.variables !== undefined && setDigest.mutate(setDigest.variables)}
          className="mt-2"
        />
      </section>
    </div>
  )
}
