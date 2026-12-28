import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import {
  AudioWaveform,
  Check,
  CircleAlert,
  Ellipsis,
  FolderInput,
  Search,
  CircleMinus,
  Trash2,
  TriangleAlert,
} from "lucide-react"

import { Cover } from "@/components/cover"
import { NotFound } from "@/components/not-found"
import { PlayButton, ReviewPlayerProvider, usePlayer } from "@/components/review-player"
import { useMusicViews } from "@/components/music-views"
import { EmptyState, ErrorState, SectionError } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { SkeletonHeader, SkeletonRows } from "@/components/ui/skeleton"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Spinner } from "@/components/ui/spinner"
import { api, type DownloadJob, type ReviewReport, type ReviewTrack } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import { useDownloads, useUndoableRemoveDownload } from "@/lib/downloads"
import { canRemove, mayReview } from "@/lib/roles"
import { requesterLabel, useMe } from "@/lib/session"
import { formatRuntime, formatTrackTime, plural } from "@/lib/format"
import { TIER_TEXT, tierOf } from "@/lib/quality"
import { cn } from "@/lib/utils"
import { albumParams } from "@/lib/library-checks"
import { PageFrame } from "@/pages/placeholder-pages"

export function ReviewPage() {
  const me = useMe()
  // Only people the server imports for; anyone else gets what a missing page shows.
  return mayReview(me.permissions) ? <Review /> : <NotFound />
}

function Review() {
  const downloads = useDownloads()
  const waiting = (downloads.data ?? []).filter((job) => job.status === "ready")
  const imported = (downloads.data ?? []).filter((job) => job.status === "imported").slice(0, 5)

  return (
    <ReviewPlayerProvider>
    <PageFrame title="Review" wide>
      {downloads.isPending ? (
        <ReviewSkeleton />
      ) : downloads.isError && !downloads.data ? (
        <ErrorState error={downloads.error} retry={() => void downloads.refetch()} />
      ) : waiting.length === 0 ? (
        <EmptyState
          illumination={0.5}
          title="Nothing waiting for review"
          action={
            <Button nativeButton={false} render={<Link to="/" search={{}} />}>
              Find an album
            </Button>
          }
        />
      ) : (
        <ul className="mt-4 divide-y divide-border/60">
          {waiting.map((job, i) => (
            <ReviewCard key={job.id} job={job} lead={i === 0} />
          ))}
        </ul>
      )}

      {imported.length > 0 && (
        <section className="mt-section">
          <h2 className="type-section">Recently imported</h2>
          <ul className="mt-3 divide-y divide-border/60">
            {imported.map((job) => (
              <ImportedRow key={job.id} job={job} />
            ))}
          </ul>
        </section>
      )}
      {/* Room for the player bar. */}
      <div className="h-24" aria-hidden />
    </PageFrame>
    </ReviewPlayerProvider>
  )
}

/** A review card's shape: the cover, the title block and its action, then the tracks. */
function ReviewSkeleton() {
  return (
    <div className="mt-4 pt-2">
      <SkeletonHeader cover="size-24 sm:size-28" />
      <SkeletonRows count={6} art="number" className="mt-group" />
    </div>
  )
}

/**
 * Imported lately: like every album row in the app, it opens the album's page (which
 * says it's in your library). Find another copy and Remove sit under ⋯, as on the
 * iPhone's row.
 */
function ImportedRow({ job }: { job: DownloadJob }) {
  const me = useMe()
  const navigate = useNavigate()
  const artwork = useArtwork(job.parent, job.title)
  const remove = useUndoableRemoveDownload("Removed")
  const artist = artwork.data?.artist ?? job.parent
  const title = artwork.data?.album ?? job.title
  return (
    <li className="flex items-center gap-1">
      <Link
        to="/album/$artist/$title"
        params={albumParams(artist, title)}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-xl px-2 py-3 text-left transition-colors outline-none hover:bg-accent/50 focus-visible:bg-accent/50"
      >
        <Cover src={artwork.data?.thumb} alt="" className="cover-row" />
        <div className="min-w-0 flex-1">
          <p className="truncate type-body">{title}</p>
          <p className="truncate type-footnote text-muted-foreground">
            {[artist, importedWhen(job.imported_at)].filter(Boolean).join(", ")}
          </p>
        </div>
        <Check className="size-4 shrink-0 text-q-lossless" aria-label="In your library" />
      </Link>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label="More"
          render={<Button variant="ghost" size="icon" className="size-11 shrink-0 rounded-xl text-muted-foreground" />}
        >
          <Ellipsis />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem
            onClick={() => void navigate({ to: "/", search: { q: [artist, title].filter(Boolean).join(" ") } })}
          >
            <Search /> Find another copy
          </DropdownMenuItem>
          {canRemove(me, job.requested_by) && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuItem variant="destructive" onClick={() => remove(job.id)}>
                <CircleMinus /> Remove
              </DropdownMenuItem>
            </>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
    </li>
  )
}

/** "today at 09:08", "yesterday", or a date, which reads better than a full timestamp. */
function importedWhen(at: number | null): string {
  if (!at) return "recently"
  const when = new Date(at * 1000)
  const time = when.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })
  // Calendar days, so 23:00 on Monday is "yesterday" on Tuesday and not on Wednesday.
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
  const days = Math.round((midnight(new Date()) - midnight(when)) / 86_400_000)
  if (days <= 0) return `today at ${time}`
  if (days === 1) return `yesterday at ${time}`
  return when.toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" })
}

/** Only the first card's Approve is filled, so the page has one first thing to do. */
function ReviewCard({ job, lead }: { job: DownloadJob; lead: boolean }) {
  const me = useMe()
  const requester = requesterLabel(me, job.requested_by)
  const own = job.requested_by === me.username
  // Someone else's download, or your own when imports need approval: say who has to act.
  const canImport = me.permissions.approve || (own && me.can_import)
  const client = useQueryClient()
  const artwork = useArtwork(job.parent, job.title)
  const report = useQuery({
    queryKey: ["review", job.id, job.review],
    queryFn: ({ signal }) => api.review(job.id, signal),
    enabled: job.review === "ready",
    retry: false,
  })
  // What's wrong with the album as a whole blocks the import until someone accepts it.
  const faulty = !!report.data?.faults.length && !job.faults_accepted && !!report.data.blocked_reason
  // A failed import is an error toast (the mutation cache's), said once.
  // Maybe the rest of an album the library has part of: joining it is someone's call.
  const restOf = faulty ? report.data?.maybe_rest_of : null
  // Joined as they are, two songs would share a track: they can go after the album instead.
  const putAfter = report.data?.put_after ?? null
  const importRelease = useMutation({
    mutationFn: async (join: boolean | "after" = false) => {
      if (join === "after") {
        const put = await api.putAfter(job.id)
        if (put.blocked_reason) throw new Error(put.blocked_reason)
      } else if (join) {
        const joined = await api.joinRest(job.id)
        if (joined.blocked_reason) throw new Error(joined.blocked_reason)
      } else if (faulty) {
        const accepted = await api.acceptFaults(job.id)
        if (accepted.blocked_reason) throw new Error(accepted.blocked_reason)
      }
      return api.importRelease(job.id)
    },
    // Move the card to "added" as soon as the server says so; the fresh list follows.
    // Queued behind a library fix, it isn't in yet: it waits, still ready.
    onSuccess: (result) =>
      client.setQueryData<DownloadJob[]>(["downloads"], (jobs) =>
        jobs?.map((j) =>
          j.id !== job.id
            ? j
            : result.queued
              ? { ...j, import_queued: true, import_error: null }
              : { ...j, status: "imported", imported_to: result.folder, imported_at: Math.floor(Date.now() / 1000) },
        ),
      ),
    onSettled: () => {
      void client.invalidateQueries({ queryKey: ["downloads"] })
      void client.invalidateQueries({ queryKey: ["review", job.id] })
    },
  })
  // Delete goes at once with Undo in a toast; nothing to confirm (Mail, round 9).
  // Asked for, or waiting behind a library fix to go in.
  const importing = importRelease.isPending || job.import_queued
  const discard = useUndoableRemoveDownload()
  const navigate = useNavigate()
  const album = report.data?.album ?? artwork.data?.album ?? job.title
  const primary = (
    <Button
      size="action"
      className="flex-1 sm:flex-none"
      variant={faulty || !lead ? "outline" : "default"}
      disabled={!canImport || !report.data || (!!report.data.blocked_reason && !faulty) || importing}
      hidden={!restOf && !!putAfter}
      onClick={() => importRelease.mutate(false)}
    >
      {(importRelease.isPending && !importRelease.variables) || job.import_queued
        ? <Spinner />
        : canImport && (requester ? <Check /> : <FolderInput />)}
      {!canImport
        ? "Waiting for approval"
        : restOf
          ? "Import as its own album"
          : faulty
            ? "Import anyway"
            : requester
              ? "Approve"
              : "Import"}
    </Button>
  )
  const join = putAfter && canImport ? (
    <Button
      size="action"
      className="flex-1 sm:flex-none"
      variant={lead ? "default" : "outline"}
      disabled={importing}
      onClick={() => importRelease.mutate("after")}
      title={putAfter.folder}
    >
      {importRelease.isPending && importRelease.variables === "after" ? <Spinner /> : <FolderInput />}
      Put after {putAfter.folder.split("/").pop()} as {putAfter.first}–{putAfter.last}
    </Button>
  ) : restOf && canImport && (
    <Button
      size="action"
      className="flex-1 sm:flex-none"
      variant={lead ? "default" : "outline"}
      disabled={importing}
      onClick={() => importRelease.mutate(true)}
      title={restOf}
    >
      {importRelease.isPending && importRelease.variables === true ? <Spinner /> : <FolderInput />}
      Join it to {restOf.split("/").pop()}
    </Button>
  )
  const more = (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label="More"
        render={<Button variant="outline" size="icon-action" disabled={importing} />}
      >
        <Ellipsis />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem
          onClick={() =>
            void navigate({ to: "/", search: { q: [report.data?.album_artist ?? job.parent, album].filter(Boolean).join(" ") } })
          }
        >
          <Search /> Find another copy
        </DropdownMenuItem>
        {canRemove(me, job.requested_by) && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onClick={() => discard(job.id)}>
              <Trash2 /> Delete
            </DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
  const actions = (
    <>
      {more}
      {primary}
      {join}
    </>
  )

  const artistName = report.data?.album_artist ?? artwork.data?.artist ?? job.parent ?? null
  const views = useMusicViews()

  return (
    <li className="py-6 first:pt-2">
      <header className="flex flex-wrap items-center gap-4">
        <button
          type="button"
          onClick={() => views.openAlbum({ artist: artistName, title: report.data?.album ?? job.title })}
          aria-label={`About ${report.data?.album ?? job.title}`}
          className="rounded-2xl outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <Cover
            src={artwork.data?.cover}
            pending={artwork.isPending}
            alt=""
            className="size-24 rounded-2xl shadow-lg sm:size-28"
          />
        </button>
        <div className="min-w-0 flex-1">
          <h2 className="line-clamp-2 type-section sm:truncate">
            {album}
          </h2>
          <p className="truncate text-muted-foreground">
            {artistName ? (
              <Link
                to="/artist/$name"
                params={{ name: artistName }}
                className="underline-offset-4 hover:text-foreground hover:underline"
              >
                {artistName}
              </Link>
            ) : (
              "Unknown artist"
            )}
            {report.data?.year ? `, ${report.data.year}` : ""}
            {requester ? `, for ${requester}` : ""}
          </p>
          <Verdict report={report.data ?? null} />
          {job.import_error && !importing && (
            <p className="mt-1 flex items-center gap-2 type-detail text-destructive">
              <CircleAlert className="size-4 shrink-0" /> {job.import_error}
            </p>
          )}
        </div>
        <div className="hidden items-center gap-2 sm:flex">{actions}</div>
      </header>

      {report.isError && (
        <SectionError error={report.error} retry={() => void report.refetch()} busy={report.isFetching} />
      )}
      {report.data && <ReportBody report={report.data} jobId={job.id} />}
      {job.review !== "ready" && (
        <>
          <p className="mt-group flex items-center gap-2 type-detail text-muted-foreground">
            <AudioWaveform className="size-4 animate-pulse motion-reduce:animate-none" />
            Checking every file
          </p>
          {/* The tracklist's shape while each file is checked, so nothing jumps when it lands. */}
          <SkeletonRows count={Math.min(job.files.length || 6, 8)} art="number" className="mt-3" />
        </>
      )}
      {/* Phones: the decision stays in reach while scrolling a long tracklist. */}
      <div className="sticky bottom-[calc(var(--chrome-bottom)+var(--player-height,0px))] z-10 -mx-page flex items-center gap-2 bg-background/85 px-page py-3 backdrop-blur-md sm:hidden">
        {actions}
      </div>
    </li>
  )
}

/** The release in a line: a tick when it plays cleanly, its quality, the track count and length;
 * then what stands in the way, if anything. */
function Verdict({ report }: { report: ReviewReport | null }) {
  if (!report) return null
  const problems = report.tracks.filter((t) => t.problem).length
  const clean = !report.blocked_reason && problems === 0
  const main = mainQuality(report)
  const runtime = formatRuntime(report.tracks.reduce((sum, t) => sum + (t.duration_secs ?? 0), 0))
  return (
    <>
      <p className="mt-2 flex items-center gap-2 type-detail tabular-nums">
        {clean && <Check className="size-4 shrink-0 text-q-lossless" aria-label="Plays cleanly" />}
        {main && <span className={TIER_TEXT[main.tier]}>{main.label}</span>}
        <span className="text-muted-foreground">
          {[plural(report.tracks.length, "track"), runtime].filter(Boolean).join(", ")}
        </span>
      </p>
      {report.blocked_reason ? (
        <p className="mt-1 flex items-center gap-2 type-detail text-destructive">
          <CircleAlert className="size-4 shrink-0" /> {report.blocked_reason}
        </p>
      ) : problems > 0 ? (
        <p className="mt-1 flex items-center gap-2 type-detail text-warning">
          <TriangleAlert className="size-4 shrink-0" /> {plural(problems, "track")} to look at
        </p>
      ) : null}
    </>
  )
}

/** The quality most tracks share (skipped ones aside), so the release reads as one line. */
function mainQuality(report: ReviewReport): { label: string; tier: ReturnType<typeof tierOf> } | null {
  const counts = new Map<string, { n: number; tier: ReturnType<typeof tierOf> }>()
  for (const t of report.tracks) {
    if (t.skipped || !t.quality_label) continue
    const seen = counts.get(t.quality_label)
    counts.set(t.quality_label, { n: (seen?.n ?? 0) + 1, tier: tierOf(t.quality) })
  }
  let best: { label: string; tier: ReturnType<typeof tierOf>; n: number } | null = null
  for (const [label, { n, tier }] of counts) if (!best || n > best.n) best = { label, tier, n }
  return best && { label: best.label, tier: best.tier }
}

function ReportBody({ report, jobId }: { report: ReviewReport; jobId: string }) {
  return (
    <div className="mt-4">
      {(report.faults.length > 0 || report.warnings.length > 0 || report.conflicts.length > 0) && (
        <ul className="space-y-1 pb-2 type-detail">
          {report.faults.map((fault) => (
            <li key={fault} className="flex gap-2">
              <CircleAlert className="mt-0.5 size-3.5 shrink-0 text-destructive" /> {fault}
            </li>
          ))}
          {report.warnings.map((warning) => (
            <li key={warning} className="flex gap-2 text-muted-foreground">
              <TriangleAlert className="mt-0.5 size-3.5 shrink-0 text-warning" /> {warning}
            </li>
          ))}
          {report.conflicts.slice(0, 3).map((conflict) => (
            <li key={conflict} className="flex gap-2 text-destructive">
              <CircleAlert className="mt-0.5 size-3.5 shrink-0" /> Already in your library: {conflict}
            </li>
          ))}
        </ul>
      )}

      <ol className="-mx-2 grid gap-x-6 lg:grid-cols-2">
        {report.tracks.map((track) => (
          <TrackRow
            key={track.file}
            track={track}
            jobId={jobId}
            album={report.album}
            mainLabel={mainQuality(report)?.label ?? null}
          />
        ))}
      </ol>
    </div>
  )
}

function TrackRow({
  track,
  jobId,
  album,
  mainLabel,
}: {
  track: ReviewTrack
  jobId: string
  album: string
  mainLabel: string | null
}) {
  const tier = tierOf(track.quality)
  const player = usePlayer()
  const playable = {
    jobId,
    file: track.file,
    title: track.title,
    subtitle: [track.artist, album, track.quality_label].filter(Boolean).join(", "),
    cutoffHz: track.cutoff_hz,
    sampleRate: track.quality?.sample_rate,
  }
  const active = player?.current?.jobId === jobId && player.current.file === track.file
  return (
    <li
      className={cn(
        "grid grid-cols-[28px_minmax(0,1fr)_auto] items-start gap-x-3 rounded-xl px-2 py-2",
        active && "bg-primary/10",
        track.skipped && "text-tertiary-foreground",
      )}
      title={`From ${track.file}`}
    >
      <span className="flex justify-end">
        <PlayButton track={playable} label={track.track} />
      </span>
      <span className="min-w-0">
        <span className="block truncate type-detail">{track.title}</span>
        {track.skipped ? (
          <span className="mt-0.5 block type-footnote text-muted-foreground">
            Already in your library
          </span>
        ) : track.replaces ? (
          <span className="mt-0.5 block type-footnote text-q-lossless">
            Replaces your {track.replaces}
          </span>
        ) : null}
        {track.problem && (
          <span
            className={cn("mt-0.5 block type-footnote", track.suspect_transcode ? "text-warning" : "text-destructive")}
          >
            {track.problem}
          </span>
        )}
      </span>
      <span className="text-right type-footnote">
        {track.quality_label && track.quality_label !== mainLabel && (
          <span className={cn("block", TIER_TEXT[tier])}>{track.quality_label}</span>
        )}
        <button
          type="button"
          onClick={() => player?.showSpectrogram(playable)}
          title="Show the spectrogram"
          className="block text-tertiary-foreground underline-offset-2 outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring"
        >
          {track.suspect_transcode && track.cutoff_hz ? `${Math.round(track.cutoff_hz / 1000)} kHz, ` : ""}
          {formatTrackTime(track.duration_secs)}
        </button>
      </span>
    </li>
  )
}
