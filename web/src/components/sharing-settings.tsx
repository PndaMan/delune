import { useMutation, useQueryClient } from "@tanstack/react-query"
import { RefreshCw } from "lucide-react"
import { useState } from "react"

import { SaveError } from "@/components/save-state"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { plural } from "@/lib/format"
import {
  type SharingSettings,
  type SharingStatus,
  type SpeedSchedule,
  sharingApi,
  useSharingStatus,
} from "@/lib/sharing"
import { cn } from "@/lib/utils"
import { errorText } from "@/lib/api"
import { Spinner } from "@/components/ui/spinner"
import { SkeletonRows } from "@/components/ui/skeleton"

type Live = {
  status: SharingStatus
  settings: SharingSettings
  /** Save this change now; the screen shows it at once and rolls back if the server says no. */
  set: (patch: Partial<SharingSettings>) => void
  setPort: (port: number) => void
  error: string | null
  /** Sends the change that failed again. */
  retry: () => void
}

/**
 * The sharing settings, saved as they change. Everything here applies on the server straight
 * away, so there's nothing to save or restart.
 */
function useSharingLive(): Live | null {
  const client = useQueryClient()
  const status = useSharingStatus()
  const [error, setError] = useState<string | null>(null)
  const save = useMutation({
    meta: { quiet: true },
    mutationFn: sharingApi.update,
    onMutate: async (next: SharingSettings) => {
      await client.cancelQueries({ queryKey: ["sharing"] })
      const before = client.getQueryData<SharingStatus>(["sharing"])
      if (before) client.setQueryData<SharingStatus>(["sharing"], { ...before, settings: next })
      setError(null)
      return { before }
    },
    onError: (e, _next, context) => {
      if (context?.before) client.setQueryData(["sharing"], context.before)
      setError(errorText(e))
    },
    onSuccess: (next) => client.setQueryData(["sharing"], next),
  })
  const port = useMutation({
    meta: { quiet: true },
    mutationFn: sharingApi.setPort,
    onMutate: () => setError(null),
    onError: (e) => {
      setError(errorText(e))
      void client.invalidateQueries({ queryKey: ["sharing"] })
    },
    onSuccess: (next) => client.setQueryData(["sharing"], next),
  })

  if (!status.data) return null
  const settings = status.data.settings
  return {
    status: status.data,
    settings,
    set: (patch) => save.mutate({ ...settings, ...patch }),
    setPort: (value) => port.mutate(value),
    error,
    retry: () => {
      if (save.isError && save.variables) save.mutate(save.variables)
      else if (port.isError && port.variables !== undefined) port.mutate(port.variables)
    },
  }
}

function ErrorLine({ error, retry }: { error: string | null; retry?: () => void }) {
  return <SaveError error={error} retry={retry} />
}

function loading() {
  return <SkeletonRows count={5} art="none" />
}

/**
 * A field that saves when you leave it or press Enter, not on every key. It follows the saved
 * value, so a refused change snaps back.
 */
function CommitInput({
  value,
  onCommit,
  multiline,
  ...props
}: {
  value: string
  onCommit: (value: string) => void
  multiline?: boolean
} & Omit<React.InputHTMLAttributes<HTMLInputElement>, "value" | "onChange">) {
  const [text, setText] = useState(value)
  // Follow the saved value when it changes underneath, such as a refused change rolling back.
  const [saved, setSaved] = useState(value)
  if (saved !== value) {
    setSaved(value)
    setText(value)
  }
  const commit = () => {
    if (text !== value) onCommit(text)
  }
  if (multiline) {
    return (
      <textarea
        rows={3}
        value={text}
        placeholder={props.placeholder}
        maxLength={props.maxLength}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        className={cn(input, "h-auto py-2")}
      />
    )
  }
  return (
    <input
      {...props}
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur()
        if (e.key === "Escape") setText(value)
      }}
      className={cn(input, props.className)}
    />
  )
}

/** A number that may be empty for "no limit". */
function NumberInput({
  value,
  onCommit,
  min,
  max,
  placeholder,
}: {
  value: number | null
  onCommit: (value: number | null) => void
  min?: number
  max?: number
  placeholder?: string
}) {
  return (
    <CommitInput
      type="number"
      inputMode="numeric"
      min={min}
      max={max}
      placeholder={placeholder}
      value={value === null ? "" : String(value)}
      onCommit={(text) => onCommit(text.trim() === "" ? null : Number(text))}
    />
  )
}

/** A label and a short number box on one flat row, saved when you leave it. */
function NumberRow({
  label,
  value,
  min,
  max,
  onCommit,
}: {
  label: string
  value: number | null
  min: number
  max: number
  onCommit: (value: number) => void
}) {
  return (
    <label className="flex items-center justify-between gap-4 border-b py-3">
      <span className="type-body">{label}</span>
      <span className="w-24">
        <CommitInput
          type="number"
          inputMode="numeric"
          min={min}
          max={max}
          value={value === null ? "" : String(value)}
          onCommit={(text) => text.trim() !== "" && onCommit(Number(text))}
          className="text-right tabular-nums"
        />
      </span>
    </label>
  )
}

/** A flat row: a label and its switch. */
function SwitchRow({
  label,
  checked,
  disabled,
  onChange,
}: {
  label: string
  checked: boolean
  disabled?: boolean
  onChange: (on: boolean) => void
}) {
  return (
    <label className={cn("flex items-center justify-between gap-4 border-b py-3", !disabled && "cursor-pointer")}>
      <span className="type-body">{label}</span>
      <Switch checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </label>
  )
}

/** Speed limits and how many albums come down at once. */
export function TransfersPanel() {
  const live = useSharingLive()
  if (!live) return loading()
  const { settings, set } = live

  return (
    <div className="space-y-4">
      <ErrorLine error={live.error} retry={live.retry} />
      <div className="grid gap-x-6 gap-y-5 pt-2 sm:grid-cols-2">
        <Field label="Albums downloading at once">
          <NumberInput
            min={1}
            max={100}
            value={settings.downloads_at_once}
            placeholder="No limit"
            onCommit={(downloads_at_once) => set({ downloads_at_once })}
          />
        </Field>
        <Field label="Download speed limit (KiB/s)">
          <NumberInput
            min={0}
            value={settings.download_limit_kib}
            placeholder="No limit"
            onCommit={(download_limit_kib) => set({ download_limit_kib })}
          />
        </Field>
        <Field label="Upload speed limit (KiB/s)">
          <NumberInput
            min={0}
            value={settings.speed_limit_kib}
            placeholder="No limit"
            onCommit={(speed_limit_kib) => set({ speed_limit_kib })}
          />
        </Field>
        <ScheduleFields
          schedule={settings.schedule ?? null}
          active={live.status.scheduled}
          onChange={(schedule) => set({ schedule })}
        />
      </div>
    </div>
  )
}

/** Turn sharing on, choose how generous to be, and see what's shared. Every change applies now. */
export function SharingSettingsPanel() {
  const client = useQueryClient()
  const live = useSharingLive()
  const rescan = useMutation({
    mutationFn: sharingApi.rescan,
    onSuccess: () => void client.invalidateQueries({ queryKey: ["sharing"] }),
  })
  if (!live) return loading()
  const { status: s, settings, set } = live

  return (
    <div className="max-w-2xl space-y-4">
      <ErrorLine error={live.error} retry={live.retry} />
      <div>
        <SwitchRow
          label="Share my library"
          checked={settings.enabled}
          disabled={!s.library_dir}
          onChange={(enabled) => set({ enabled })}
        />
        {settings.enabled && (
          <div className="flex items-center gap-3 border-b py-3 type-body">
            {s.scanning ? (
              <span className="flex items-center gap-2 text-muted-foreground">
                <Spinner className="size-4" /> Indexing
              </span>
            ) : s.error ? (
              <span className="text-destructive">{s.error}</span>
            ) : (
              <span
                className="tabular-nums text-muted-foreground"
                title={s.last_scan ? `Indexed ${new Date(s.last_scan * 1000).toLocaleString()}` : undefined}
              >
                {plural(s.files, "file")} in {plural(s.folders, "folder")}
              </span>
            )}
            <Button
              variant="ghost"
              size="icon-sm"
              className="ml-auto"
              aria-label="Rescan"
              title="Rescan"
              disabled={s.scanning || rescan.isPending}
              onClick={() => rescan.mutate()}
            >
              <Spinner icon={RefreshCw} spinning={rescan.isPending} />
            </Button>
          </div>
        )}
        <SwitchRow
          label="Only share with people who share"
          checked={settings.refuse_leechers}
          onChange={(refuse_leechers) => set({ refuse_leechers })}
        />
        <SwitchRow label="Away" checked={settings.away} onChange={(away) => set({ away })} />
        <SwitchRow
          label="Reconnect automatically"
          checked={settings.auto_reconnect}
          onChange={(auto_reconnect) => set({ auto_reconnect })}
        />
        <SwitchRow label="Forward the port (UPnP)" checked={settings.upnp} onChange={(upnp) => set({ upnp })} />
      </div>

      <div className="grid gap-x-6 gap-y-5 pt-2 sm:grid-cols-2">
        <div className="sm:col-span-2">
          <NumberRow label="Upload slots" min={1} max={20} value={settings.slots} onCommit={(slots) => set({ slots })} />
          <NumberRow
            label="Files per person"
            min={1}
            max={10000}
            value={settings.queue_per_user}
            onCommit={(queue_per_user) => set({ queue_per_user })}
          />
          <NumberRow
            label="Pass searches on to others"
            min={0}
            max={50}
            value={settings.distributed_children}
            onCommit={(distributed_children) => set({ distributed_children })}
          />
          {s.port_locked ? (
            <div className="flex items-center justify-between gap-4 border-b py-3">
              <span className="type-body">Port</span>
              <span className="type-body tabular-nums text-muted-foreground">{s.listen_port ?? "Not listening"}</span>
            </div>
          ) : (
            <NumberRow
              label="Port"
              min={1024}
              max={65535}
              value={s.listen_port}
              onCommit={(port) => live.setPort(port)}
            />
          )}
        </div>
        <Field label="Shared folder name">
          <CommitInput value={settings.share_name} onCommit={(share_name) => set({ share_name })} />
        </Field>
        <Field label="Profile" wide>
          <CommitInput
            multiline
            maxLength={1000}
            placeholder="Sharing with delune"
            value={settings.description ?? ""}
            onCommit={(text) => set({ description: text || null })}
          />
        </Field>
        <Field label="Blocked people" wide>
          <CommitInput
            multiline
            placeholder="One username per line"
            value={settings.banned.join("\n")}
            onCommit={(text) => set({ banned: text.split("\n") })}
          />
        </Field>
      </div>
    </div>
  )
}

const input = "h-10 pointer-coarse:h-11 w-full rounded-xl border bg-background/50 px-3 type-body outline-none focus:border-primary/50"

function Field({
  label,
  hint,
  wide,
  children,
}: {
  label: string
  hint?: string
  wide?: boolean
  children: React.ReactNode
}) {
  return (
    <label className={cn("block", wide && "sm:col-span-2")}>
      <span className="type-body">{label}</span>
      {hint ? <span className="mt-0.5 mb-2 block type-footnote text-muted-foreground">{hint}</span> : <span className="mb-2 block" />}
      {children}
    </label>
  )
}

const EVENING: Omit<SpeedSchedule, "time_zone"> = {
  start_minute: 18 * 60,
  end_minute: 23 * 60,
  upload_limit_kib: 256,
  download_limit_kib: null,
}

function toClock(minute: number) {
  return `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`
}

function fromClock(value: string) {
  const [hours, minutes] = value.split(":").map(Number)
  return (hours || 0) * 60 + (minutes || 0)
}

function limitInput(value: number | null, onChange: (next: number | null) => void) {
  return <NumberInput min={0} value={value} placeholder="No limit" onCommit={onChange} />
}

/** Slower (or faster) transfers for part of each day. */
function ScheduleFields({
  schedule,
  active,
  onChange,
}: {
  schedule: SpeedSchedule | null
  active: boolean
  onChange: (schedule: SpeedSchedule | null) => void
}) {
  const set = (patch: Partial<SpeedSchedule>) => schedule && onChange({ ...schedule, ...patch })
  return (
    <div className="space-y-4 border-t pt-4 sm:col-span-2">
      <label className="flex cursor-pointer items-start gap-3">
        <Switch
          checked={schedule !== null}
          onCheckedChange={(on) =>
            onChange(on ? { ...EVENING, time_zone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC" } : null)
          }
          className="mt-0.5"
        />
        <span className="min-w-0 flex-1">
          <span className="block type-body">
            Different speeds at certain times
            {active && (
              <span className="ml-2 type-footnote text-q-lossless">In force now</span>
            )}
          </span>
          {schedule && <span className="mt-0.5 block type-footnote text-muted-foreground">{schedule.time_zone}</span>}
        </span>
      </label>
      {schedule && (
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="From">
            <CommitInput
              type="time"
              value={toClock(schedule.start_minute)}
              onCommit={(text) => set({ start_minute: fromClock(text) })}
            />
          </Field>
          <Field label="Until">
            <CommitInput
              type="time"
              value={toClock(schedule.end_minute)}
              onCommit={(text) => set({ end_minute: fromClock(text) })}
            />
          </Field>
          <Field label="Upload limit then (KiB/s)">
            {limitInput(schedule.upload_limit_kib, (upload_limit_kib) => set({ upload_limit_kib }))}
          </Field>
          <Field label="Download limit then (KiB/s)">
            {limitInput(schedule.download_limit_kib, (download_limit_kib) => set({ download_limit_kib }))}
          </Field>
        </div>
      )}
    </div>
  )
}
