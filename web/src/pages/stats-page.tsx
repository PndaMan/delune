import { Link } from "@tanstack/react-router"
import { RefreshCw } from "lucide-react"
import { useQueryClient } from "@tanstack/react-query"
import { Fragment, useState } from "react"

import { ErrorState, LoadingState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { errorText, toApiError } from "@/lib/api"
import { formatAgo, formatBytes, plural } from "@/lib/format"
import { formatListeningTime, type StatShare, useLibraryStats } from "@/lib/library-stats"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"
import { Spinner } from "@/components/ui/spinner"

/** Opened from Search's home feed. */
const SEARCH = { to: "/", label: "Search" }

const TIER_COLOUR: Record<string, string> = {
  hires: "bg-q-hires",
  lossless: "bg-q-lossless",
  lossy: "bg-q-lossy",
}

/** The library at a glance, and how it has grown through delune. */
export function StatsPage() {
  const stats = useLibraryStats()
  const client = useQueryClient()
  const me = useMe()
  const [refreshing, setRefreshing] = useState(false)
  const s = stats.data

  const recount = async () => {
    setRefreshing(true)
    try {
      const res = await fetch("/api/v1/stats?fresh=true")
      if (!res.ok) throw await toApiError(res)
      client.setQueryData(["library", "stats"], await res.json())
    } catch (error) {
      toast(errorText(error), "error")
    } finally {
      setRefreshing(false)
    }
  }

  if (stats.isPending) {
    return (
      <PageFrame title="Your library" wide back={SEARCH}>
        <LoadingState />
      </PageFrame>
    )
  }
  if (!s) {
    return (
      <PageFrame title="Your library" wide back={SEARCH}>
        <ErrorState error={stats.error} retry={() => void stats.refetch()} />
      </PageFrame>
    )
  }

  return (
    <PageFrame
      title="Your library"
      wide
      back={SEARCH}
      action={
        <Button
          variant="ghost"
          size="icon"
          onClick={() => void recount()}
          disabled={refreshing}
          aria-label={`Count again (counted ${formatAgo(s.computed_at)})`}
          title={`Counted ${formatAgo(s.computed_at)}`}
        >
          <Spinner icon={RefreshCw} spinning={refreshing} />
        </Button>
      }
    >
      {/* One number leads; the rest of the totals are a single line of facts under it, as on an Apple Music album. */}
      <p className="mt-2 flex items-baseline gap-3">
        <span className="type-hero leading-none tabular-nums">{s.albums.toLocaleString()}</span>
        <span className="type-section font-normal text-muted-foreground">albums</span>
      </p>
      <p className="mt-3 type-body text-muted-foreground tabular-nums">
        {[
          plural(s.artists, "artist"),
          plural(s.songs, "song"),
          `${formatListeningTime(s.seconds)} of music`,
          formatBytes(s.bytes),
        ].map((fact, i, all) => (
          // The separator sits outside the unbreakable fact, so the line can wrap between facts at 360 px.
          <Fragment key={fact}>
            <span className="whitespace-nowrap">
              {fact}
              {i < all.length - 1 && ","}
            </span>
            {i < all.length - 1 && " "}
          </Fragment>
        ))}
      </p>

      {/* Sound quality is what delune is for, so it gets the full width before the lists. */}
      <Card title="Sound quality" className="mt-10 max-w-3xl">
        <div className="flex h-3 overflow-hidden rounded-full bg-muted" aria-hidden>
          {s.qualities.map((q) => (
            <span
              key={q.label}
              className={cn("h-full", TIER_COLOUR[q.tier ?? "lossy"], q.label.includes("under") && "opacity-60")}
              style={{ width: `${(q.count / Math.max(s.songs, 1)) * 100}%` }}
            />
          ))}
        </div>
        <ul className="mt-3">
          {s.qualities.map((q) => (
            <Line key={q.label} label={q.label} value={`${plural(q.count, "song")}${q.bytes > 0 ? `, ${formatBytes(q.bytes)}` : ""}`}>
              <span className={cn("size-2.5 shrink-0 self-center rounded-full", TIER_COLOUR[q.tier ?? "lossy"])} aria-hidden />
            </Line>
          ))}
        </ul>
      </Card>

      <div className="mt-10 grid gap-x-16 gap-y-10 pb-24 lg:grid-cols-2">
        <Card title="Most albums">
          <Ranked items={s.top_artists} unit="album" linkArtist />
        </Card>

        <Card title="By decade">
          <Columns items={s.decades} />
        </Card>

        {s.genres.length > 0 && (
          <Card title="Genres">
            <Ranked items={s.genres} unit="song" />
          </Card>
        )}

        {s.imports.length > 0 && (
          <Card title="Added through delune" note={plural(s.imports.reduce((n, m) => n + m.count, 0), "album")}>
            <Columns items={s.imports.slice(-12).map((m) => ({ ...m, label: monthLabel(m.label) }))} />
          </Card>
        )}

        {s.importers.length > 1 && (
          <Card title="Who added the most">
            <Ranked items={s.importers} unit="album" showBytes />
          </Card>
        )}

        {me.permissions.soulseek && s.top_peers.length > 0 && (
          <Card title="Downloaded most from">
            <Ranked items={s.top_peers} unit="file" showBytes linkPeer />
          </Card>
        )}
      </div>
    </PageFrame>
  )
}

function monthLabel(month: string) {
  const [year, m] = month.split("-").map(Number)
  return new Date(year, m - 1, 1).toLocaleDateString(undefined, { month: "short", year: "2-digit" })
}

function Card({
  title,
  note,
  className,
  children,
}: {
  title: string
  note?: string
  className?: string
  children: React.ReactNode
}) {
  return (
    <section className={className}>
      <div className="mb-3 flex items-baseline justify-between gap-3">
        <h2 className="type-section">{title}</h2>
        {note && <span className="type-footnote text-muted-foreground tabular-nums">{note}</span>}
      </div>
      {children}
    </section>
  )
}

/** A flat row: what it is on the left, how many on the right, a hairline under it. */
function Line({ label, value, children }: { label: React.ReactNode; value: string; children?: React.ReactNode }) {
  return (
    <li className="flex items-baseline gap-3 border-b border-border/60 py-3 last:border-b-0">
      {children}
      <span className="min-w-0 flex-1 truncate type-body">{label}</span>
      <span className="shrink-0 type-footnote text-muted-foreground tabular-nums">{value}</span>
    </li>
  )
}

/** Top lists as ranked rows, the way the iPhone app shows them: a quiet rank, the name, the count. */
function Ranked({
  items,
  unit,
  showBytes,
  linkArtist,
  linkPeer,
}: {
  items: StatShare[]
  unit: string
  showBytes?: boolean
  linkArtist?: boolean
  linkPeer?: boolean
}) {
  return (
    <ol>
      {items.slice(0, 8).map((item, i) => {
        const label = linkArtist ? (
          <Link to="/artist/$name" params={{ name: item.label }} className="hover:underline">
            {item.label}
          </Link>
        ) : linkPeer ? (
          <Link to="/soulseek/users/$username" params={{ username: item.label }} className="hover:underline">
            {item.label}
          </Link>
        ) : (
          item.label
        )
        return (
          <Line
            key={item.label}
            label={label}
            value={`${plural(item.count, unit)}${showBytes && item.bytes > 0 ? `, ${formatBytes(item.bytes)}` : ""}`}
          >
            <span className="w-7 shrink-0 type-body font-semibold text-muted-foreground tabular-nums">{i + 1}</span>
          </Line>
        )
      })}
    </ol>
  )
}

/** Vertical bars with labels underneath, for things in order (decades, months). */
function Columns({ items }: { items: StatShare[] }) {
  const most = Math.max(1, ...items.map((i) => i.count))
  return (
    <div className="flex h-44 items-end gap-2">
      {items.map((item) => (
        <div key={item.label} className="flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-2">
          <span className="type-footnote text-muted-foreground tabular-nums">{item.count}</span>
          <div
            className={cn("w-full max-w-10 rounded-t-md", item.count === most ? "bg-foreground" : "bg-tertiary-foreground")}
            style={{ height: `${Math.max((item.count / most) * 100, 3)}%` }}
            title={`${item.label}: ${item.count}`}
          />
          <span className="w-full truncate text-center type-footnote text-muted-foreground">{item.label}</span>
        </div>
      ))}
    </div>
  )
}
