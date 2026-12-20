import { Link, useNavigate } from "@tanstack/react-router"
import {
  ArrowUpToLine,
  Bookmark,
  CircleAlert,
  Ellipsis,
  CircleCheck,
  History,
  ListMusic,
  LoaderCircle,
  Pause,
  Play,
  Search,
  Trash2,
  UserRoundSearch,
} from "lucide-react"
import { useState } from "react"

import { UploadButton } from "@/components/upload-dialog"
import { ConfirmStrip } from "@/components/confirm-strip"
import { Cover } from "@/components/cover"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { useMusicViews } from "@/components/music-views"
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
import { FailedLine, StartingRow } from "@/components/starting"
import { type DownloadJob, errorText, type JobFile } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import {
  describeJob,
  useAnotherSource,
  useBulkDownloads,
  useDownloads,
  useRemoveDownload,
  useToggleDownload,
} from "@/lib/downloads"
import { toast } from "@/lib/toast"
import { isStarting, startKey, useStartOf } from "@/lib/optimistic"
import { isActive, useHunts } from "@/lib/hunts"
import { useRequests } from "@/lib/requests"
import { canRemove } from "@/lib/roles"
import { personName, requesterLabel, useMe } from "@/lib/session"
import { formatBytes } from "@/lib/format"
import { DELETE_DOWNLOAD } from "@/lib/removal"
import { parseTrackName } from "@/lib/track-name"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"

export function DownloadsPage() {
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
        <section className="mt-6">
          <SectionHeader title="Ready to check" to="/review" />
          <ul>
            {ready.map((job) => (
              <JobCard key={job.id} job={job} />
            ))}
          </ul>
        </section>
      )}
      <RequestsSection />
      <HuntsSection />
      {downloads.isPending ? (
        <div className="mt-8 space-y-3">
          {[0, 1].map((i) => (
            <div key={i} className="h-28 animate-pulse rounded-2xl bg-muted/40" />
          ))}
        </div>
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
            <section className={ready.length || asked || hunting ? "mt-10" : "mt-6"}>
              {(ready.length > 0 || asked || hunting) && <SectionHeader title="On the way" />}
              <ul>
                {onTheWay.map((job) => (
                  <JobCard key={job.id} job={job} />
                ))}
              </ul>
            </section>
          )}
          {failed.length > 0 && (
            <section className="mt-10">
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

/** Everything at once: pause what's running, clear what's done or failed. */
/** The page's ⋯: Wishlist and History, then the bulk actions that apply. */
function BulkMenu({ running, finished, failed }: { running: boolean; finished: boolean; failed: boolean }) {
  const bulk = useBulkDownloads()
  const navigate = useNavigate()
  const me = useMe()
  const run = (action: "clear-finished" | "clear-failed" | "pause-all") =>
    bulk.mutate(action, { onError: (error) => toast(errorText(error), "error") })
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
          <DropdownMenuItem onClick={() => void navigate({ to: "/", search: { wishlist: true } })}>
            <Bookmark /> Wishlist
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onClick={() => void navigate({ to: "/history" })}>
          <History /> History
        </DropdownMenuItem>
        {anyBulk && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem disabled={!running} onClick={() => run("pause-all")}>
              <Pause /> Pause all
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!finished} onClick={() => run("clear-finished")}>
              <CircleCheck /> Clear finished
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!failed} onClick={() => run("clear-failed")}>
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
  const [confirming, setConfirming] = useState(false)
  const artwork = useArtwork(job.parent, job.title)
  const views = useMusicViews()
  const remove = useRemoveDownload()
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
      <StartingRow starting={starting} className="flex items-center gap-4 py-3">
        <button
          type="button"
          onClick={() =>
            views.openAlbum({ artist: artwork.data?.artist ?? job.parent, title: artwork.data?.album ?? job.title })
          }
          aria-label={`About ${artwork.data?.album ?? job.title}`}
          className="rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {/* Progress is a ring over the cover, as on the iPhone, not a bar under the row. */}
          <Cover
            src={artwork.data?.thumb}
            pending={artwork.isPending}
            alt=""
            status={running ? { kind: "downloading", progress } : undefined}
            className="size-16 rounded-xl sm:size-20"
          />
        </button>
        <div className="min-w-0 flex-1">
          <p className="truncate text-[16px] font-semibold">{artwork.data?.album ?? job.title}</p>
          <p className="truncate text-sm text-muted-foreground">
            {artwork.data?.artist ?? job.parent}
            {requester && <span>, for {personName(requester)}</span>}
          </p>
          <p
            className={cn(
              "mt-1.5 flex items-center gap-2 text-[13.5px]",
              job.status === "ready" && "text-q-lossless",
              job.status === "failed" && "text-destructive",
              (running || job.status === "cancelled") && "text-muted-foreground",
            )}
          >
            {job.status === "ready" ? (
              <CircleCheck className="size-4 shrink-0" />
            ) : job.status === "failed" ? (
              <CircleAlert className="size-4 shrink-0" />
            ) : null}
            <span className="line-clamp-2 sm:truncate">{describeJob(job)}</span>
          </p>
        </div>
        {running && (
          <div className="text-right text-sm text-muted-foreground tabular-nums">
            <p className="text-foreground">{Math.round(progress * 100)}%</p>
            <p className="hidden sm:block">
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
                disabled={toggle.isPending}
                aria-label={running ? "Pause download" : "Resume download"}
                title={running ? "Pause" : "Resume"}
              >
                {running ? <Pause /> : <Play />}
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
                  <DropdownMenuItem variant="destructive" onClick={() => setConfirming(true)}>
                    <Trash2 /> Delete
                  </DropdownMenuItem>
                </>
              )}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </StartingRow>

      {failure.reason && <FailedLine className="pb-3" reason={failure.reason} onDismiss={failure.dismiss} />}

      {confirming && (
        <ConfirmStrip
          className="border-t"
          question={DELETE_DOWNLOAD}
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            setConfirming(false)
            remove.mutate(job.id)
          }}
        />
      )}

      {open && (
        <ol className="px-3 py-3 sm:px-5">
          {job.files.map((file) => (
            <FileRow key={file.path} file={file} />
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

function FileRow({ file }: { file: JobFile }) {
  const { title, position } = parseTrackName(file.name)
  const pct = file.size ? Math.round((file.bytes / file.size) * 100) : 0
  return (
    <li className="grid grid-cols-[28px_minmax(0,1fr)_auto] items-center gap-x-4 rounded-lg px-2 py-2 text-[14px] sm:grid-cols-[28px_minmax(0,1fr)_110px_80px]">
      <span className="text-right text-muted-foreground/70">{position ?? ""}</span>
      <span className="min-w-0">
        <span className="block truncate">{title}</span>
        {file.error && <span className="block truncate text-[12.5px] text-destructive">{file.error}</span>}
      </span>
      <span
        className={cn(
          "text-right text-[13px] sm:text-left",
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
      <span className="hidden text-right text-[13px] text-muted-foreground sm:block">{formatBytes(file.size)}</span>
    </li>
  )
}
