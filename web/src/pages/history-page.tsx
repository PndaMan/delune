import { getRouteApi, Link } from "@tanstack/react-router"

import { AlbumRowLink } from "@/components/album-row-link"
import { Choice } from "@/components/choice"
import { Cover } from "@/components/cover"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { SkeletonRows } from "@/components/ui/skeleton"
import type { DownloadJob } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import { useDownloads } from "@/lib/downloads"
import { type HistoryFilter } from "@/lib/history-filters"
import { type MusicRequest, REQUEST_STATUS, useRequests } from "@/lib/requests"
import { personName, useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"

type Entry = {
  key: string
  at: number
  who: string | null
  title: string
  artist: string | null
  what: string
  tone: "good" | "bad" | "warn" | "plain"
  link: "/downloads" | "/review"
  /** The cover the server sent, when it did (requests do). */
  cover?: string | null
}

const FILTERS: [HistoryFilter, string][] = [
  ["all", "All"],
  ["imported", "Added"],
  ["requests", "Requests"],
  ["problems", "Failed"],
]

const route = getRouteApi("/history")

function fromJob(job: DownloadJob): Entry {
  const imported = job.status === "imported"
  return {
    key: `job-${job.id}`,
    at: job.imported_at ?? job.created_at,
    who: job.requested_by,
    title: job.title,
    artist: job.parent,
    what: imported
      ? "Added"
      : job.status === "failed"
        ? "Failed"
        : job.status === "cancelled"
          ? "Stopped"
          : job.status === "ready"
            ? "In review"
            : "Downloading",
    tone: imported ? "good" : job.status === "failed" ? "bad" : "plain",
    link: job.status === "ready" || imported ? "/review" : "/downloads",
  }
}

function fromRequest(request: MusicRequest): Entry {
  return {
    key: `request-${request.id}`,
    at: request.requested_at,
    who: request.requested_by,
    title: request.title,
    artist: request.artist,
    what: `${REQUEST_STATUS[request.status]}${request.reason ? `, ${request.reason}` : ""}`,
    tone:
      request.status === "available"
        ? "good"
        : request.status === "failed"
          ? "bad"
          : request.status === "declined"
            ? "warn"
            : "plain",
    link: "/downloads",
    cover: request.cover,
  }
}

/** Everything someone asked for, downloaded and added to the library, newest first. */
export function HistoryPage() {
  const me = useMe()
  const downloads = useDownloads()
  const requests = useRequests()
  // The filter and whose history are in the link, so back (and a shared link) keeps them.
  const search = route.useSearch()
  const navigate = route.useNavigate()
  const filter = search.show ?? "all"
  // Your own history first; people who approve can switch to someone else's, or everyone's.
  const person = search.who ?? me.username
  const setFilter = (show: HistoryFilter) =>
    void navigate({ search: (old) => ({ ...old, show: show === "all" ? undefined : show }), replace: true })
  const setPerson = (who: string) =>
    void navigate({ search: (old) => ({ ...old, who: who === me.username ? undefined : who }), replace: true })

  const entries = [
    ...(downloads.data ?? []).map(fromJob).filter(() => filter !== "requests"),
    ...(requests.data ?? []).map(fromRequest).filter(() => filter === "all" || filter === "requests"),
  ]
    .filter((e) => filter !== "imported" || e.what.startsWith("Added"))
    .filter((e) => filter !== "problems" || e.tone === "bad" || e.tone === "warn" || e.what === "Stopped")
    .filter((e) => person === "everyone" || e.who === person)
    .sort((a, b) => b.at - a.at)

  const people = [
    ...new Set([
      ...(downloads.data ?? []).map((j) => j.requested_by),
      ...(requests.data ?? []).map((r) => r.requested_by),
    ]),
  ]
    .filter((p): p is string => !!p)
    .sort()

  return (
    <PageFrame
      title="History"
      wide
      back={{ to: "/downloads", label: "Downloads" }}
      action={
        me.permissions.approve &&
        people.length > 1 && (
          <Choice
            value={person}
            onChange={setPerson}
            options={[
              { value: "everyone", label: "Everyone" },
              ...people.map((p) => ({ value: p, label: p === me.username ? "You" : personName(p) })),
            ]}
            label="Whose history"
            className="h-9 rounded-full px-3 type-detail"
          />
        )
      }
    >
      <div className="mt-4 flex flex-wrap items-center gap-2">
        {FILTERS.map(([id, label]) => (
          <button
            key={id}
            type="button"
            aria-pressed={filter === id}
            onClick={() => setFilter(id)}
            className="h-9 rounded-full border px-4 type-detail text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring aria-pressed:border-transparent aria-pressed:bg-foreground aria-pressed:text-background"
          >
            {label}
          </button>
        ))}
      </div>

      {downloads.isPending || requests.isPending ? (
        <SkeletonRows art="large" count={6} className="mt-3" />
      ) : entries.length === 0 && (downloads.isError || requests.isError) ? (
        <ErrorState
          error={downloads.error ?? requests.error}
          retry={() => {
            void downloads.refetch()
            void requests.refetch()
          }}
        />
      ) : entries.length === 0 ? (
        <EmptyState
          illumination={0.2}
          title="Nothing here yet"
          action={
            <Button nativeButton={false} render={<Link to="/" search={{}} />}>
              Find an album
            </Button>
          }
        />
      ) : (
        <ol className="mt-3 pb-4">
          {entries.map((entry) => (
            <HistoryRow key={entry.key} entry={entry} showWho={person === "everyone" && entry.who !== me.username} />
          ))}
        </ol>
      )}
    </PageFrame>
  )
}

const THIS_YEAR = new Date().getFullYear()

function HistoryRow({ entry, showWho }: { entry: Entry; showWho: boolean }) {
  const artwork = useArtwork(entry.artist, entry.title)
  // Day and month, as on the iPhone; the year only when it isn't this one.
  const date = new Date(entry.at * 1000)
  const when = date.toLocaleDateString(undefined, {
    day: "numeric",
    month: "short",
    year: date.getFullYear() === THIS_YEAR ? undefined : "numeric",
  })
  return (
    <li className="border-b last:border-b-0">
      <div className="flex items-center gap-inline py-2">
        <AlbumRowLink artist={artwork.data?.artist ?? entry.artist} title={entry.title} className="gap-inline">
          <Cover
            src={entry.cover ?? artwork.data?.thumb}
            pending={!entry.cover && artwork.isPending}
            alt=""
            className="size-14 shrink-0 rounded-xl"
          />
          {/* The album, then its artist and what happened, in the outcome's colour: two lines, as on the wishlist. */}
          <div className="min-w-0 flex-1">
            <p className="truncate type-row-title font-medium">{artwork.data?.album ?? entry.title}</p>
            <p className="truncate type-detail text-muted-foreground">
              {artwork.data?.artist ?? entry.artist ?? "Unknown artist"},{" "}
              <span
                className={cn(
                  entry.tone === "good" ? "text-q-lossless" : entry.tone === "bad" ? "text-destructive" : entry.tone === "warn" && "text-warning",
                )}
              >
                {entry.what.charAt(0).toLowerCase() + entry.what.slice(1)}
              </span>
              {showWho && entry.who && `, for ${personName(entry.who)}`}
            </p>
          </div>
        </AlbumRowLink>
        <Link
          to={entry.link}
          className="shrink-0 type-footnote text-muted-foreground tabular-nums underline-offset-4 hover:text-foreground hover:underline"
        >
          {when}
        </Link>
      </div>
    </li>
  )
}
