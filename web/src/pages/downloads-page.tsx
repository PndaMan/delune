import { getRouteApi, Link, useNavigate } from "@tanstack/react-router"
import {
  ArrowUpToLine,
  Bookmark,
  Ellipsis,
  CircleCheck,
  History,
  ListMusic,
  Pause,
  Play,
  RotateCw,
  Search,
  Trash2,
  UserRoundSearch,
} from "lucide-react"
import { useState } from "react"

import { AlbumRowLink } from "@/components/album-row-link"
import { UploadButton } from "@/components/upload-dialog"
import { Cover } from "@/components/cover"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { HuntsSection } from "@/components/hunts-section"
import { RequestsSection } from "@/components/requests-section"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { SectionHeader } from "@/components/section-header"
import { SkeletonRows } from "@/components/ui/skeleton"
import { FailedLine, StartingRow } from "@/components/starting"
import { type DownloadJob, errorText, type JobFile } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import {
  describeJob,
  fileReason,
  useAnotherSource,
  useBulkDownloads,
  useDownloads,
  useToggleDownload,
  useUndoableClear,
  useUndoableRemoveDownload,
} from "@/lib/downloads"
import { toast } from "@/lib/toast"
import { isStarting, startKey, useStartOf } from "@/lib/optimistic"
import { isActive, useHunts } from "@/lib/hunts"
import { useRequests } from "@/lib/requests"
import { useOpenWishlist } from "@/lib/wishlist"
import { canRemove } from "@/lib/roles"
import { personName, requesterLabel, useMe } from "@/lib/session"
import { formatBytes } from "@/lib/format"
import { parseTrackName } from "@/lib/track-name"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"

/**
 * "Track 3 of 10" after a comma reads "Radiohead, track 3 of 10". Errors and lines that start with a
 * Soulseek name keep their case: names are case-sensitive, and an error may start with one.
 */
function stateText(job: DownloadJob): string {
  const text = describeJob(job)
  if (job.status === "failed" || (job.username && text.startsWith(job.username))) return text
  return text.charAt(0).toLowerCase() + text.slice(1)
}

const downloadsRoute = getRouteApi("/downloads")

export function DownloadsPage() {
  const focusRequests = !!downloadsRoute.useSearch().requests
  const downloads = useDownloads()
  // Imported albums are done; they're listed under Review's "Recently imported".
  const all = downloads.data ?? []
  const jobs = all.filter((job) => job.status !== "imported")
  const going = jobs.filter((job) => job.status !== "failed" && job.status !== "cancelled")
  const failed = jobs.filter((job) => job.status === "failed" || job.status === "cancelled")
  // What's ready to check leads, as on the iPhone; then requests, best copies, the rest on the way.
  const ready = going.filter((job) => job.status === "ready")
  const onTheWay = going.filter((job) => job.status !== "ready")
  const hunting = (useHunts().data ?? []).some(isActive)
  const asked = (useRequests().data ?? []).length > 0

  return (
    <PageFrame
      title="Downloads"
      wide
      action={
        <div className="flex items-center gap-1">
          <UploadButton />
          <BulkMenu
            running={jobs.some((j) => j.status === "queued" || j.status === "downloading")}
            finished={all.some((j) => j.status === "imported")}
            failed={failed.length > 0}
          />
        </div>
      }
    >
      {ready.length > 0 && (
        <section className="mt-group">
          <SectionHeader title="Ready to check" to="/review" />
          <ul>
            {ready.map((job) => (
              <JobCard key={job.id} job={job} />
            ))}
          </ul>
        </section>
      )}
      <RequestsSection focus={focusRequests} />
      <HuntsSection />
      {downloads.isPending ? (
        <SkeletonRows art="large" count={4} className="mt-group" />
      ) : downloads.isError && !downloads.data ? (
        <ErrorState error={downloads.error} retry={() => void downloads.refetch()} />
      ) : jobs.length === 0 && hunting ? null : jobs.length === 0 ? (
        <EmptyState
          illumination={0.25}
          title="Nothing downloading"
          action={
            <Button nativeButton={false} render={<Link to="/" search={{}} />}>
              Find an album
            </Button>
          }
        />
      ) : (
        <>
          {onTheWay.length > 0 && (
            <section className={ready.length || asked || hunting ? "mt-section" : "mt-group"}>
              {(ready.length > 0 || asked || hunting) && <SectionHeader title="On the way" />}
              <ul>
                {onTheWay.map((job) => (
                  <JobCard key={job.id} job={job} />
                ))}
              </ul>
            </section>
          )}
          {failed.length > 0 && (
            <section className="mt-section">
              <SectionHeader title="Failed" />
              <ul>
                {failed.map((job) => (
                  <JobCard key={job.id} job={job} />
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </PageFrame>
  )
}

/** The page's ⋯: Wishlist and History, then the bulk actions that apply. */
function BulkMenu({ running, finished, failed }: { running: boolean; finished: boolean; failed: boolean }) {
  const bulk = useBulkDownloads()
  const clear = useUndoableClear()
  const navigate = useNavigate()
  const openWishlist = useOpenWishlist()
  const me = useMe()
  const pauseAll = () => bulk.mutate("pause-all", { onError: (error) => toast(errorText(error), "error") })
  const anyBulk = running || finished || failed
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label="More"
        render={<Button variant="ghost" size="icon" />}
      >
        <Ellipsis />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {me.permissions.search && me.permissions.download && (
          <DropdownMenuItem onClick={openWishlist}>
            <Bookmark /> Wishlist
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onClick={() => void navigate({ to: "/history" })}>
          <History /> History
        </DropdownMenuItem>
        {anyBulk && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem disabled={!running} onClick={pauseAll}>
              <Pause /> Pause all
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!finished} onClick={() => clear("clear-finished")}>
              <CircleCheck /> Clear finished
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!failed} onClick={() => clear("clear-failed")}>
              <Trash2 /> Clear failed
            </DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

export function JobCard({ job }: { job: DownloadJob }) {
  const [open, setOpen] = useState(false)
  const artwork = useArtwork(job.parent, job.title)
  // Mail's delete: the row goes at once, Undo for six seconds, the files go when the toast does.
  const remove = useUndoableRemoveDownload()
  const toggle = useToggleDownload()
  const elsewhere = useAnotherSource()
  const stopped = job.status === "failed" || job.status === "cancelled"
  const progress = job.total_bytes ? job.bytes / job.total_bytes : 0
  const running = job.status === "queued" || job.status === "downloading"
  // Fetched by a command or from Bandcamp: it can't be resumed, only fetched again.
  const fetched = job.folder === ""
  const me = useMe()
  const requester = requesterLabel(me, job.requested_by)
  // Just asked for, or another source on its way: the server has nothing to act on yet.
  const starting = isStarting(job)
  const removable = !starting && canRemove(me, job.requested_by)
  // Try someone else shows a starting row at once; if nobody else has it, this row says so.
  const failure = useStartOf(["downloads"], startKey(job.id))
  const navigate = useNavigate()

  return (
    <li className="border-b last:border-b-0">
      <StartingRow starting={starting} className="flex items-center gap-inline py-2">
        {/* Cover and title open the album, as every album row does; the row's buttons sit beside. */}
        <AlbumRowLink artist={artwork.data?.artist ?? job.parent} title={artwork.data?.album ?? job.title}>
          {/* Progress is a ring over the cover, as on the iPhone, not a bar under the row. */}
          <Cover
            src={artwork.data?.thumb}
            pending={artwork.isPending}
            alt=""
            status={running ? { kind: "downloading", progress } : undefined}
            className="cover-row"
          />
        {/* Two lines, as on History and the wishlist: the album, then its artist and where it's at, in its colour. */}
        <div className="min-w-0 flex-1">
          <p className="truncate type-row-title font-medium">{artwork.data?.album ?? job.title}</p>
          <p
            className={cn("type-detail text-muted-foreground", job.status === "failed" ? "line-clamp-2" : "truncate")}
            title={describeJob(job)}
          >
            {artwork.data?.artist ?? job.parent}
            {requester && `, for ${personName(requester)}`}
            {/* Ready to check and the Review button already say it's ready; only a check under way is news. */}
            {!(job.status === "ready" && job.review !== "checking" && job.review !== "waiting") && (
              <>
                ,{" "}
                <span
                  className={cn(
                    job.status === "ready" && job.review !== "checking" && job.review !== "waiting" && "text-q-lossless",
                    job.status === "failed" && "text-destructive",
                    job.status === "downloading" && "text-foreground",
                  )}
                >
                  {/* Phones: the figure leads the line; wider screens have it in its own column. */}
                  {running && <span className="sm:hidden">{Math.round(progress * 100)}%, </span>}
                  {stateText(job)}
                </span>
              </>
            )}
          </p>
        </div>
        </AlbumRowLink>
        {running && (
          <div className="hidden shrink-0 text-right type-detail text-muted-foreground tabular-nums sm:block">
            <p className="font-medium text-foreground">{Math.round(progress * 100)}%</p>
            <p>
              {formatBytes(job.bytes)} of {formatBytes(job.total_bytes)}
            </p>
          </div>
        )}
        {/* One control for the next step; everything else under ⋯ (iPhone: the job sheet). */}
        <div className="flex items-center gap-1">
          {job.status === "ready" ? (
            <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/review" />}>
              Review
            </Button>
          ) : (
            removable &&
            (running || (stopped && !fetched)) && (
              <Button
                variant="ghost"
                size="icon"
                onClick={() => toggle.mutate({ id: job.id, action: running ? "stop" : "resume" })}
                aria-label={running ? "Pause download" : job.status === "failed" ? "Try again" : "Resume download"}
                title={running ? "Pause" : job.status === "failed" ? "Try again" : "Resume"}
              >
                {/* A failed one tries again (↻, as on the iPhone); ▷ is only for one you paused. */}
                {running ? <Pause /> : job.status === "failed" ? <RotateCw /> : <Play />}
              </Button>
            )
          )}
          <DropdownMenu>
            <DropdownMenuTrigger
              aria-label={`More for ${artwork.data?.album ?? job.title}`}
              render={<Button variant="ghost" size="icon" className="text-muted-foreground" />}
            >
              <Ellipsis />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-48">
              {!starting && job.waiting_for_slot !== null && job.waiting_for_slot > 1 && (
                <DropdownMenuItem onClick={() => toggle.mutate({ id: job.id, action: "prioritise" })}>
                  <ArrowUpToLine /> Start next
                </DropdownMenuItem>
              )}
              {stopped && !fetched && (
                <DropdownMenuItem onClick={() => elsewhere.mutate(job.id)}>
                  <UserRoundSearch /> Try someone else
                </DropdownMenuItem>
              )}
              {stopped && (
                <DropdownMenuItem
                  onClick={() =>
                    void navigate({ to: "/", search: { q: [job.parent, job.title].filter(Boolean).join(" ") } })
                  }
                >
                  <Search /> Find another copy
                </DropdownMenuItem>
              )}
              <DropdownMenuItem onClick={() => setOpen(!open)}>
                <ListMusic /> {open ? "Hide files" : "Show files"}
              </DropdownMenuItem>
              {removable && (
                <>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem variant="destructive" onClick={() => remove(job.id)}>
                    <Trash2 /> Delete
                  </DropdownMenuItem>
                </>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </StartingRow>

      {failure.reason && <FailedLine className="pb-3" reason={failure.reason} onDismiss={failure.dismiss} />}

      {open && (
        <ol className="px-3 py-3 sm:px-5">
          {job.files.map((file) => (
            <FileRow key={file.path} file={file} job={job} />
          ))}
        </ol>
      )}
    </li>
  )
}

const FILE_STATUS: Record<JobFile["status"], string> = {
  waiting: "Waiting",
  connecting: "Connecting",
  queued: "In queue",
  starting: "Starting",
  transferring: "Downloading",
  done: "Done",
  failed: "Failed",
  cancelled: "Cancelled",
}

function FileRow({ file, job }: { file: JobFile; job: DownloadJob }) {
  const { title, position } = parseTrackName(file.name)
  const pct = file.size ? Math.round((file.bytes / file.size) * 100) : 0
  const reason = fileReason(file, job)
  return (
    <li className="grid grid-cols-[28px_minmax(0,1fr)_auto] items-center gap-x-4 rounded-lg px-2 py-2 type-detail sm:grid-cols-[28px_minmax(0,1fr)_110px_80px]">
      <span className="text-right text-tertiary-foreground">{position ?? ""}</span>
      <span className="min-w-0">
        <span className="block truncate">{title}</span>
        {reason && <span className="block truncate text-destructive">{reason}</span>}
      </span>
      <span
        className={cn(
          "text-right sm:text-left",
          file.status === "done"
            ? "text-q-lossless"
            : file.status === "failed"
              ? "text-destructive"
              : "text-muted-foreground",
        )}
      >
        {file.status === "transferring" ? `${pct}%` : FILE_STATUS[file.status]}
        {file.status === "queued" && file.place_in_queue ? `, #${file.place_in_queue}` : ""}
      </span>
      <span className="hidden text-right text-muted-foreground sm:block">{formatBytes(file.size)}</span>
    </li>
  )
}
