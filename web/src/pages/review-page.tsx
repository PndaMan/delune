import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { Dialog } from "@base-ui/react/dialog"
import {
  AudioWaveform,
  Check,
  ChevronRight,
  CircleAlert,
  Disc3,
  Ellipsis,
  FolderInput,
  Search,
  Trash2,
  TriangleAlert,
  X,
} from "lucide-react"
import { useState } from "react"

import { Cover } from "@/components/cover"
import { PlayButton, ReviewPlayerProvider, usePlayer } from "@/components/review-player"
import { useMusicViews } from "@/components/music-views"
import { useAlbum } from "@/lib/music"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { SkeletonHeader, SkeletonRows } from "@/components/ui/skeleton"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Spinner } from "@/components/ui/spinner"
import { api, type DownloadJob, type ReviewReport, type ReviewTrack, errorText } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import { useDownloads, useUndoableRemoveDownload } from "@/lib/downloads"
import { useLibraryAlbum } from "@/lib/library"
import { canRemove } from "@/lib/roles"
import { requesterLabel, useMe } from "@/lib/session"
import { formatRuntime, formatTrackTime, plural } from "@/lib/format"
import { TIER_TEXT, tierOf } from "@/lib/quality"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"

export function ReviewPage() {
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

function ImportedRow({ job }: { job: DownloadJob }) {
  const artwork = useArtwork(job.parent, job.title)
  const [open, setOpen] = useState(false)
  return (
    <li>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="flex w-full items-center gap-3 rounded-xl px-2 py-3 text-left transition-colors outline-none hover:bg-accent/50 focus-visible:bg-accent/50"
      >
        <Cover src={artwork.data?.thumb} alt="" className="size-10 rounded-lg" />
        <div className="min-w-0 flex-1">
          <p className="truncate type-body">{artwork.data?.album ?? job.title}</p>
          <p className="truncate type-footnote text-muted-foreground">{artwork.data?.artist ?? job.parent}</p>
        </div>
        <span className="flex items-center gap-2 type-footnote text-q-lossless">
          <Check className="size-4" /> <span className="hidden sm:inline">In your library</span>
        </span>
        <ChevronRight className="size-4 text-muted-foreground" />
      </button>
      <ImportedDialog job={job} open={open} onClose={() => setOpen(false)} />
    </li>
  )
}

/** What an import brought in: where it went, and what the library holds now. */
function ImportedDialog({ job, open, onClose }: { job: DownloadJob; open: boolean; onClose: () => void }) {
  const me = useMe()
  const views = useMusicViews()
  const artwork = useArtwork(job.parent, job.title)
  const library = useLibraryAlbum(open ? job.parent : null, open ? job.title : null)
  const inLibrary = library.data?.state === "in-library" ? library.data : null
  // Navidrome lists the tracks once it has scanned; until then, the album's own tracklist.
  const album = useAlbum(open && !inLibrary?.tracks.length ? (job.parent ?? null) : null, open ? job.title : null)
  const remove = useUndoableRemoveDownload("Removed")
  const requester = requesterLabel(me, job.requested_by)
  const artist = inLibrary?.artist ?? artwork.data?.artist ?? job.parent ?? null
  const title = inLibrary?.album ?? artwork.data?.album ?? job.title
  const tracks: { key: string; number: string; title: string; durationSecs?: number | null }[] = inLibrary?.tracks
    .length
    ? inLibrary.tracks.map((t, i) => ({
        key: `${t.disc}-${t.track}-${i}`,
        number: `${t.disc && t.disc > 1 ? `${t.disc}-` : ""}${t.track ?? i + 1}`,
        title: t.title,
      }))
    : (album.data?.tracks ?? []).map((t) => ({
        key: `${t.position}-${t.title}`,
        number: String(t.position),
        title: t.title,
        durationSecs: t.duration_secs,
      }))
  const folder = job.imported_to?.split("/").filter(Boolean).at(-1) ?? job.imported_to

  return (
    <Dialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-scrim backdrop-blur-md transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <Dialog.Popup className="fixed inset-x-0 bottom-0 z-50 flex max-h-[92dvh] flex-col overflow-hidden rounded-t-3xl border-t bg-card outline-none transition-transform duration-200 data-ending-style:translate-y-full data-starting-style:translate-y-full sm:inset-0 sm:m-auto sm:h-fit sm:max-h-[86dvh] sm:w-[min(92vw,620px)] sm:rounded-3xl sm:border sm:shadow-[0_40px_120px_-20px_rgb(0_0_0/0.8)] sm:data-ending-style:translate-y-0 sm:data-starting-style:translate-y-0">
          <Dialog.Close
            className="absolute top-3 right-3 z-10 flex size-9 items-center justify-center rounded-full bg-background/70 text-muted-foreground outline-none backdrop-blur hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            aria-label="Close"
          >
            <X className="size-4" />
          </Dialog.Close>

          <div className="flex items-start gap-4 p-5 pr-14 sm:gap-5 sm:p-6 sm:pr-14">
            <Cover src={artwork.data?.cover} alt="" className="size-20 shrink-0 rounded-xl shadow-lg sm:size-24" />
            <div className="min-w-0 flex-1">
              <Dialog.Title className="line-clamp-2 type-section leading-tight">
                {title}
              </Dialog.Title>
              <Dialog.Description className="mt-0.5 truncate text-muted-foreground" render={<div />}>
                {artist ? (
                  <Link
                    to="/artist/$name"
                    params={{ name: artist }}
                    onClick={onClose}
                    className="underline-offset-4 hover:text-foreground hover:underline"
                  >
                    {artist}
                  </Link>
                ) : (
                  "Unknown artist"
                )}
                {inLibrary?.year ? `, ${inLibrary.year}` : ""}
              </Dialog.Description>
              <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 type-detail text-q-lossless">
                <Check className="size-4" />
                In your library
                <span className="text-muted-foreground">
                  {[inLibrary?.quality_label, `added ${importedWhen(job.imported_at)}`].filter(Boolean).join(", ")}
                </span>
              </p>
            </div>
          </div>

          {tracks.length > 0 && (
            <ol className="scrollbar-themed max-h-[38dvh] min-h-0 overflow-y-auto border-t p-2 sm:p-3">
              {tracks.map((track) => (
                <li key={track.key}>
                  <button
                    type="button"
                    onClick={() =>
                      views.openTrack({ artist, title: track.title, album: title, durationSecs: track.durationSecs })
                    }
                    className="flex w-full items-center gap-4 rounded-lg px-3 py-2 text-left outline-none hover:bg-accent/60 focus-visible:bg-accent/60"
                  >
                    <span className="w-7 shrink-0 text-right type-footnote text-tertiary-foreground">{track.number}</span>
                    <span className="min-w-0 flex-1 truncate type-detail">{track.title}</span>
                    {track.durationSecs ? (
                      <span className="shrink-0 type-footnote text-muted-foreground">
                        {formatTrackTime(track.durationSecs)}
                      </span>
                    ) : null}
                  </button>
                </li>
              ))}
            </ol>
          )}

          <p className="border-t px-5 py-3 type-footnote text-muted-foreground sm:px-6">
            {folder ? (
              <>
                Filed under <span className="text-foreground">{folder}</span>
              </>
            ) : (
              "In your library"
            )}
            , from{" "}
            <Link
              to="/soulseek/users/$username"
              params={{ username: job.username }}
              onClick={onClose}
              className="underline-offset-4 hover:text-foreground hover:underline"
            >
              {job.username}
            </Link>
            {requester && <>, for {requester}</>}
            {!tracks.length && !library.isPending && ", Navidrome lists the songs once its scan finishes"}
          </p>

          <div className="flex flex-wrap items-center gap-2 border-t px-5 py-4 pb-[max(1rem,env(safe-area-inset-bottom))] sm:px-6">
            <Button variant="outline" onClick={() => views.openAlbum({ artist, title })}>
              <Disc3 /> About this album
            </Button>
            <Button
              variant="ghost"
              nativeButton={false}
              render={<Link to="/" search={{ q: [artist, title].filter(Boolean).join(" ") }} onClick={onClose} />}
            >
              <Search /> Find another copy
            </Button>
            {canRemove(me, job.requested_by) && (
              <Button
                variant="ghost"
                className="ml-auto text-muted-foreground"
                onClick={() => {
                  // Close first, so the dialog leaves before its row does.
                  onClose()
                  remove(job.id)
                }}
              >
                Remove
              </Button>
            )}
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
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
  const importRelease = useMutation({
    meta: { quiet: true },
    mutationFn: async () => {
      if (faulty) {
        const accepted = await api.acceptFaults(job.id)
        if (accepted.blocked_reason) throw new Error(accepted.blocked_reason)
      }
      return api.importRelease(job.id)
    },
    // Move the card to "added" as soon as the server says so; the fresh list follows.
    onSuccess: (result) =>
      client.setQueryData<DownloadJob[]>(["downloads"], (jobs) =>
        jobs?.map((j) =>
          j.id === job.id
            ? { ...j, status: "imported", imported_to: result.folder, imported_at: Math.floor(Date.now() / 1000) }
            : j,
        ),
      ),
    onSettled: () => {
      void client.invalidateQueries({ queryKey: ["downloads"] })
      void client.invalidateQueries({ queryKey: ["review", job.id] })
    },
  })
  // Delete goes at once with Undo in a toast; nothing to confirm (Mail, round 9).
  const discard = useUndoableRemoveDownload()
  const navigate = useNavigate()
  const album = report.data?.album ?? artwork.data?.album ?? job.title
  const primary = (
    <Button
      size="lg"
      className="h-11 flex-1 rounded-xl px-6 font-semibold sm:flex-none"
      variant={faulty || !lead ? "outline" : "default"}
      disabled={!canImport || !report.data || (!!report.data.blocked_reason && !faulty) || importRelease.isPending}
      onClick={() => importRelease.mutate()}
    >
      {importRelease.isPending ? <Spinner /> : canImport && (requester ? <Check /> : <FolderInput />)}
      {!canImport ? "Waiting for approval" : faulty ? "Import anyway" : requester ? "Approve" : "Import"}
    </Button>
  )
  const more = (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label="More"
        render={<Button variant="ghost" size="icon" className="size-11 rounded-xl" disabled={importRelease.isPending} />}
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
          <DropdownMenuItem variant="destructive" onClick={() => discard(job.id)}>
            <Trash2 /> Delete
          </DropdownMenuItem>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
  const actions = (
    <>
      {more}
      {primary}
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
        </div>
        <div className="hidden items-center gap-2 sm:flex">{actions}</div>
      </header>

      {importRelease.isError && (
        <p className="mt-4 rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-3 type-detail">
          {errorText(importRelease.error)}
        </p>
      )}

      {report.isError && (
        <div className="mt-4 flex flex-wrap items-center gap-3 rounded-xl border border-destructive/30 bg-destructive/10 px-4 py-3">
          <p className="min-w-0 flex-1 type-detail">{errorText(report.error)}</p>
          <Button variant="outline" size="sm" onClick={() => void report.refetch()} disabled={report.isFetching}>
            Try again
          </Button>
        </div>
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
