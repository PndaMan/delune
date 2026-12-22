import { useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { ArrowDown, ArrowUp, Ban, Check, ChevronDown, X } from "lucide-react"
import { useMemo, useState } from "react"

import { Cover } from "@/components/cover"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { useArtwork } from "@/lib/artwork"
import { formatAgo, formatBytes, formatSpeed, plural } from "@/lib/format"
import { errorText } from "@/lib/api"
import { useRemoval, withoutId } from "@/lib/removal"
import { toast, undoable } from "@/lib/toast"
import { initial } from "@/lib/session"
import {
  type HistoryPeriod,
  type SharingStatus,
  type TransferHistory,
  type TransferHour,
  type Upload,
  type UploadAlbum,
  type UploadPerson,
  type UploadRecord,
  sharingApi,
  useSharingStatus,
  useTransferHistory,
  useUploads,
} from "@/lib/sharing"
import { albumFromFolder, artistFromFolder, parseTrackName } from "@/lib/track-name"
import { cn } from "@/lib/utils"
import { SkeletonLines } from "@/components/ui/skeleton"

const PERIODS: { id: HistoryPeriod; label: string }[] = [
  { id: "7d", label: "7 days" },
  { id: "30d", label: "30 days" },
  { id: "all", label: "All time" },
]

/** What you give back to Soulseek: the balance, who takes what, and what's going out now. */
export function UploadsPage() {
  const client = useQueryClient()
  const [period, setPeriod] = useState<HistoryPeriod>("30d")
  const history = useTransferHistory(period)
  const uploads = useUploads()
  const sharing = useSharingStatus()
  const cancel = useRemoval({ queryKey: ["uploads"], remove: sharingApi.cancel, drop: withoutId<Upload>() })
  // Blocking can be taken back, so it doesn't ask: their uploads leave the list at once with Undo,
  // and the server blocks them when the toast goes.
  const ban = {
    mutate: (username: string) => {
      const before = client.getQueryData<Upload[]>(["uploads"])
      undoable({
        message: `Blocked ${username}`,
        apply: () => client.setQueryData<Upload[]>(["uploads"], (list) => list?.filter((u) => u.username !== username)),
        revert: () => client.setQueryData(["uploads"], before),
        commit: async () => {
          const current = client.getQueryData<SharingStatus>(["sharing"])?.settings
          if (current && !current.banned.includes(username)) {
            await sharingApi.update({ ...current, banned: [...current.banned, username] })
          }
          for (const key of [["sharing"], ["uploads"]]) void client.invalidateQueries({ queryKey: key })
        },
        onError: (error) => toast(errorText(error), "error"),
      })
    },
  }

  const live = useMemo(() => {
    const all = uploads.data ?? []
    return {
      running: all.filter((u) => u.status === "transferring" || u.status === "connecting"),
      queued: all.filter((u) => u.status === "queued"),
    }
  }, [uploads.data])

  const h = history.data
  const nothingYet = h && !h.all_time_uploaded_bytes && !h.recent.length && !live.running.length && !live.queued.length
  if (sharing.data && !sharing.data.settings.enabled && nothingYet) {
    return (
      <EmptyState
        illumination={0.1}
        title="You're not sharing anything yet"
        action={
          <Button
            variant="outline"
            nativeButton={false}
            render={<Link to="/settings/$section" params={{ section: "sharing" }} />}
          >
            Set up sharing
          </Button>
        }
      />
    )
  }

  return (
    <div className="space-y-section pb-24">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="type-footnote text-muted-foreground">{sharing.data?.settings.enabled === false && "Sharing is off"}</p>
        <div role="radiogroup" aria-label="Period" className="flex rounded-full border bg-card/50 p-0.5">
          {PERIODS.map((p) => (
            <button
              key={p.id}
              type="button"
              role="radio"
              aria-checked={period === p.id}
              onClick={() => setPeriod(p.id)}
              className="h-8 rounded-full px-4 type-detail text-muted-foreground transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring aria-checked:bg-foreground aria-checked:text-background"
            >
              {p.label}
            </button>
          ))}
        </div>
      </div>

      {h ? (
        <Balance history={h} period={period} />
      ) : history.isError ? (
        <ErrorState error={history.error} retry={() => void history.refetch()} className="py-10" />
      ) : (
        <SkeletonLines count={4} className="py-group" />
      )}

      <Live running={live.running} queued={live.queued} onCancel={cancel.mutate} onBan={ban.mutate} />

      {h && (h.top_people.length > 0 || h.top_albums.length > 0) && (
        <div className="grid gap-10 lg:grid-cols-2">
          <People people={h.top_people} onBan={ban.mutate} />
          <Albums albums={h.top_albums} />
        </div>
      )}

      {h && <Recent records={h.recent} />}
    </div>
  )
}

/** The seed ratio, the totals behind it, and a chart of the period. */
function Balance({ history: h, period }: { history: TransferHistory; period: HistoryPeriod }) {
  const up = h.uploaded_bytes
  const down = h.downloaded_bytes
  const ratio = down > 0 ? up / down : up > 0 ? Infinity : null
  return (
    <section>
      <div className="grid gap-6 md:grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)] md:gap-10">
        <div className="flex flex-col">
          <p className="type-footnote text-muted-foreground">Seed ratio</p>
          <p className="mt-1 flex items-baseline gap-2">
            <span
              className={cn(
                "type-hero leading-none tabular-nums",
                ratio !== null && ratio >= 1 ? "text-q-lossless" : ratio !== null && ratio < 0.5 ? "text-warning" : "",
              )}
            >
              {ratio === null ? "—" : ratio === Infinity ? "∞" : ratio.toFixed(2)}
            </span>
          </p>
          <p className="mt-4 flex flex-wrap gap-x-4 gap-y-1 type-body tabular-nums">
            <span className="flex items-center gap-2">
              <ArrowUp className="size-4" aria-label="Sent" /> {formatBytes(up)}
            </span>
            <span className="flex items-center gap-2">
              <ArrowDown className="size-4" aria-label="Received" /> {formatBytes(down)}
            </span>
          </p>
        </div>
        <Chart hours={h.hours} days={period === "7d" ? 7 : period === "30d" ? 30 : 90} />
      </div>
    </section>
  )
}

type Day = { key: string; label: string; up: number; down: number }

/** Hours grouped into the viewer's own days, the last `days` of them. */
function toDays(hours: TransferHour[], days: number): Day[] {
  const byDay = new Map<string, { up: number; down: number }>()
  for (const h of hours) {
    const key = new Date(h.hour * 1000).toLocaleDateString("en-CA")
    const day = byDay.get(key) ?? { up: 0, down: 0 }
    day.up += h.uploaded_bytes
    day.down += h.downloaded_bytes
    byDay.set(key, day)
  }
  const out: Day[] = []
  const today = new Date()
  today.setHours(12, 0, 0, 0)
  for (let i = days - 1; i >= 0; i--) {
    const date = new Date(today)
    date.setDate(today.getDate() - i)
    const key = date.toLocaleDateString("en-CA")
    const totals = byDay.get(key) ?? { up: 0, down: 0 }
    out.push({ key, label: date.toLocaleDateString(undefined, { day: "numeric", month: "short" }), ...totals })
  }
  return out
}

/** Uploads rise above the line and downloads hang below it, one bar pair a day. */
function Chart({ hours, days }: { hours: TransferHour[]; days: number }) {
  const series = useMemo(() => toDays(hours, days), [hours, days])
  const [picked, setPicked] = useState<string | null>(null)
  const peak = Math.max(1, ...series.map((d) => Math.max(d.up, d.down)))
  const shown = series.find((d) => d.key === picked) ?? null
  const width = 100 / series.length
  const gap = Math.min(width * 0.25, 0.6)

  return (
    <div className="flex min-w-0 flex-col">
      <div className="flex min-h-5 items-baseline justify-between gap-3 type-footnote">
        <span className="text-muted-foreground">{shown?.label}</span>
        {shown ? (
          <span className="tabular-nums">
            <span>↑ {formatBytes(shown.up)}</span>
            <span className="ml-3 text-muted-foreground">↓ {formatBytes(shown.down)}</span>
          </span>
        ) : null}
      </div>
      <div className="relative mt-3 h-48 sm:h-56" onMouseLeave={() => setPicked(null)}>
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="absolute inset-0 size-full" aria-hidden>
          <line x1="0" x2="100" y1="60" y2="60" className="stroke-border" strokeWidth="0.4" vectorEffect="non-scaling-stroke" />
          {series.map((d, i) => {
            const x = i * width + gap / 2
            const w = width - gap
            const upH = (d.up / peak) * 58
            const downH = (d.down / peak) * 38
            const dim = picked !== null && picked !== d.key
            return (
              <g key={d.key} opacity={dim ? 0.35 : 1}>
                {upH > 0 && <rect x={x} y={60 - upH} width={w} height={upH} rx="0.4" className="fill-foreground" />}
                {downH > 0 && <rect x={x} y={60.8} width={w} height={downH} rx="0.4" className="fill-tertiary-foreground" />}
              </g>
            )
          })}
        </svg>
        <div className="absolute inset-0 flex">
          {series.map((d) => (
            <button
              key={d.key}
              type="button"
              aria-label={`${d.label}: ${formatBytes(d.up)} up, ${formatBytes(d.down)} down`}
              onMouseEnter={() => setPicked(d.key)}
              onFocus={() => setPicked(d.key)}
              onClick={() => setPicked((current) => (current === d.key ? null : d.key))}
              className="h-full flex-1 outline-none focus-visible:bg-accent/40"
            />
          ))}
        </div>
      </div>
      <div className="mt-2 flex justify-between type-footnote text-muted-foreground">
        <span>{series[0]?.label}</span>
        <span>Today</span>
      </div>
    </div>
  )
}

function SectionTitle({ title, count, action }: { title: string; count?: number; action?: React.ReactNode }) {
  return (
    <div className="flex items-center gap-3 pb-3">
      <h2 className="type-section">{title}</h2>
      {!!count && <span className="type-footnote text-muted-foreground tabular-nums">{count.toLocaleString()}</span>}
      <div className="ml-auto">{action}</div>
    </div>
  )
}

function Live({
  running,
  queued,
  onCancel,
  onBan,
}: {
  running: Upload[]
  queued: Upload[]
  onCancel: (id: number) => void
  onBan: (username: string) => void
}) {
  const [showQueue, setShowQueue] = useState(false)
  const waitingPeople = new Set(queued.map((u) => u.username)).size
  return (
    <section>
      <SectionTitle title="Sending now" count={running.length} />
      {running.length === 0 ? (
        <p className="type-body text-muted-foreground">Nobody right now</p>
      ) : (
        <ul>
          {running.map((u) => (
            <LiveRow key={u.id} upload={u} onCancel={onCancel} onBan={onBan} />
          ))}
        </ul>
      )}
      {queued.length > 0 && (
        <div className="mt-3">
          <button
            type="button"
            onClick={() => setShowQueue((v) => !v)}
            aria-expanded={showQueue}
            className="flex w-full items-center gap-2 rounded-xl py-2 text-left type-footnote text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            <ChevronDown className={cn("size-4 transition-transform", showQueue && "rotate-180")} />
            {plural(queued.length, "file")} waiting, for {plural(waitingPeople, "person", "people")}
          </button>
          {showQueue && (
            <ul className="mt-1">
              {queued.slice(0, 200).map((u) => (
                <LiveRow key={u.id} upload={u} onCancel={onCancel} onBan={onBan} />
              ))}
            </ul>
          )}
        </div>
      )}
    </section>
  )
}

function trackOf(filename: string) {
  const parts = filename.split("\\")
  const name = parts.at(-1) ?? filename
  const album = parts.at(-2)
  return { title: parseTrackName(name).title, album: album ? albumFromFolder(album) : null }
}

function LiveRow({
  upload: u,
  onCancel,
  onBan,
}: {
  upload: Upload
  onCancel: (id: number) => void
  onBan: (username: string) => void
}) {
  const { title, album } = trackOf(u.filename)
  const progress = u.size ? Math.min(1, u.bytes / u.size) : 0
  const detail =
    u.status === "transferring"
      ? [`${formatBytes(u.bytes)} of ${formatBytes(u.size)}`, formatSpeed(u.speed)].filter(Boolean).join(", ")
      : u.status === "connecting"
        ? "Connecting"
        : formatBytes(u.size)

  return (
    <li className="border-b py-3 last:border-b-0">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="truncate type-body">{title}</p>
          <p className="truncate type-footnote text-muted-foreground">
            <Link
              to="/soulseek/users/$username"
              params={{ username: u.username }}
              className="text-foreground hover:underline"
            >
              {u.username}
            </Link>
            {album && <span>, {album}</span>}
          </p>
        </div>
        <span className="hidden shrink-0 type-footnote text-muted-foreground tabular-nums sm:block">{detail}</span>
        <BlockButton username={u.username} onBan={onBan} />
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => onCancel(u.id)}
          aria-label="Cancel upload"
          className="text-muted-foreground"
        >
          <X />
        </Button>
      </div>
      <p className="mt-1 type-footnote text-muted-foreground tabular-nums sm:hidden">{detail}</p>
      {u.status !== "queued" && (
        <div className="mt-2 h-1 overflow-hidden rounded-full bg-muted">
          <div
            className="h-full bg-foreground transition-[width] duration-500"
            style={{ width: `${Math.max(progress * 100, 2)}%` }}
          />
        </div>
      )}
    </li>
  )
}

/** Blocks at once; the toast has Undo. */
function BlockButton({
  username,
  onBan,
  className,
}: {
  username: string
  onBan: (username: string) => void
  className?: string
}) {
  return (
    <Button
      variant="ghost"
      size="icon-sm"
      onClick={() => onBan(username)}
      aria-label={`Block ${username}`}
      title={`Block ${username} from downloading`}
      className={cn("text-muted-foreground", className)}
    >
      <Ban />
    </Button>
  )
}

function People({ people, onBan }: { people: UploadPerson[]; onBan: (username: string) => void }) {
  return (
    <section>
      <SectionTitle title="Who downloads from you" />
      {people.length === 0 ? (
        <p className="type-body text-muted-foreground">Nobody in this period.</p>
      ) : (
        <ul className="space-y-1">
          {people.map((p) => (
            <li key={p.username} className="group flex items-center gap-3 rounded-xl py-2 hover:bg-accent/50">
              <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary type-body font-semibold text-muted-foreground">
                {initial(p.username)}
              </span>
              <div className="min-w-0 flex-1">
                <div className="flex items-baseline gap-2">
                  <Link
                    to="/soulseek/users/$username"
                    params={{ username: p.username }}
                    className="truncate type-body hover:underline"
                  >
                    {p.username}
                  </Link>
                  <span className="ml-auto shrink-0 type-footnote tabular-nums">{formatBytes(p.bytes)}</span>
                </div>
                <p className="type-footnote text-muted-foreground">{plural(p.files, "file")}</p>
              </div>
              <BlockButton
                username={p.username}
                onBan={onBan}
                className="sm:opacity-0 sm:group-hover:opacity-100 sm:focus-visible:opacity-100"
              />
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function Albums({ albums }: { albums: UploadAlbum[] }) {
  return (
    <section>
      <SectionTitle title="Most wanted from you" />
      {albums.length === 0 ? (
        <p className="type-body text-muted-foreground">Nothing in this period.</p>
      ) : (
        <ul className="space-y-1">
          {albums.map((a) => (
            <AlbumRow key={a.folder} album={a} />
          ))}
        </ul>
      )}
    </section>
  )
}

function AlbumRow({ album: a }: { album: UploadAlbum }) {
  const artist = artistFromFolder(a.parent)
  const artwork = useArtwork(artist, a.title)
  return (
    <li className="flex items-center gap-3 rounded-xl py-2 hover:bg-accent/50">
      <Cover src={artwork.data?.thumb} pending={artwork.isPending} alt="" className="size-12 rounded-lg" />
      <div className="min-w-0 flex-1">
        <p className="truncate type-body">{artwork.data?.album ?? albumFromFolder(a.title)}</p>
        <p className="truncate type-footnote text-muted-foreground">{artwork.data?.artist ?? artist ?? "Unknown artist"}</p>
      </div>
      <div className="shrink-0 text-right">
        <p className="type-footnote tabular-nums">{plural(a.people, "person", "people")}</p>
        <p className="type-footnote text-muted-foreground tabular-nums">{formatBytes(a.bytes)}</p>
      </div>
    </li>
  )
}

const RECENT_STEP = 15

function Recent({ records }: { records: UploadRecord[] }) {
  const [shown, setShown] = useState(RECENT_STEP)
  if (!records.length) return null
  return (
    <section>
      <SectionTitle title="Recently" />
      <ul>
        {records.slice(0, shown).map((r, i) => {
          const { title, album } = trackOf(r.filename)
          const sent = r.status === "completed"
          return (
            <li key={`${r.finished_at}-${i}`} className="flex items-center gap-3 border-b py-3 last:border-b-0">
              <span
                className={cn(
                  "flex size-7 shrink-0 items-center justify-center rounded-full",
                  sent ? "bg-q-lossless/15 text-q-lossless" : "bg-muted text-muted-foreground",
                )}
                aria-label={sent ? "Sent" : r.status === "failed" ? "Failed" : "Stopped"}
              >
                {sent ? <Check className="size-3.5" /> : <X className="size-3.5" />}
              </span>
              <div className="min-w-0 flex-1">
                <p className="truncate type-body">{title}</p>
                <p className="truncate type-footnote text-muted-foreground">
                  <Link
                    to="/soulseek/users/$username"
                    params={{ username: r.username }}
                    className="text-foreground hover:underline"
                  >
                    {r.username}
                  </Link>
                  {album && <span>, {album}</span>}
                  {!sent && <span>, {r.reason ?? (r.status === "failed" ? "failed" : "stopped")}</span>}
                </p>
              </div>
              <div className="shrink-0 text-right type-footnote text-muted-foreground tabular-nums">
                <p>{formatAgo(r.finished_at)}</p>
                {sent && <p className="hidden sm:block">{formatBytes(r.size)}</p>}
              </div>
            </li>
          )
        })}
      </ul>
      {records.length > shown && (
        <Button variant="ghost" className="mt-2 w-full" onClick={() => setShown((n) => n + RECENT_STEP * 2)}>
          Show more
        </Button>
      )}
    </section>
  )
}
