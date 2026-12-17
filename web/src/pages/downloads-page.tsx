import { Link, useNavigate } from "@tanstack/react-router"
import {
  ArrowUpToLine,
  Bookmark,
  ChevronDown,
  CircleAlert,
  Ellipsis,
  CircleCheck,
  History,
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
import { isActive, useHunts } from "@/lib/hunts"
import { canRemove } from "@/lib/roles"
import { requesterLabel, useMe } from "@/lib/session"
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
  const hunting = (useHunts().data ?? []).some(isActive)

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
          {going.length > 0 && (
            <ul className="mt-6 space-y-3">
              {going.map((job) => (
                <JobCard key={job.id} job={job} />
              ))}
            </ul>
          )}
          {failed.length > 0 && (
            <section className="mt-10">
              <SectionHeader title="Failed" />
              <ul className="space-y-3">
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
        render={<Button variant="ghost" size="icon" disabled={bulk.isPending} />}
      >
        {bulk.isPending ? <LoaderCircle className="animate-spin" /> : <Ellipsis />}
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
  const removable = canRemove(me, job.requested_by)

  return (
    <li className="overflow-hidden rounded-2xl border bg-card/60">
      <div className="flex items-center gap-5 p-4 sm:p-5">
        <button
          type="button"
          onClick={() =>
            views.openAlbum({ artist: artwork.data?.artist ?? job.parent, title: artwork.data?.album ?? job.title })
          }
          aria-label={`About ${artwork.data?.album ?? job.title}`}
          className="rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <Cover
            src={artwork.data?.thumb}
            pending={artwork.isPending}
            alt=""
            className="size-16 rounded-xl sm:size-20"
          />
        </button>
        <div className="min-w-0 flex-1">
          <p className="truncate text-[16px] font-semibold">{artwork.data?.album ?? job.title}</p>
          <p className="truncate text-sm text-muted-foreground">
            {artwork.data?.artist ?? job.parent}
            {requester && <span className="text-muted-foreground/70">, for {requester}</span>}
            <span className="sm:hidden">
              {running || job.status === "failed" ? `, ${Math.round(progress * 100)}%` : ""}
            </span>
          </p>
          <p
            className={cn(
              "mt-2 flex items-center gap-2 text-[13.5px]",
              job.status === "ready" && "text-q-lossless",
              job.status === "failed" && "text-destructive",
              running && "text-muted-foreground",
            )}
          >
            {job.status === "ready" ? (
              <CircleCheck className="size-4 shrink-0" />
            ) : job.status === "failed" ? (
              <CircleAlert className="size-4 shrink-0" />
            ) : running ? (
              <LoaderCircle className="size-4 shrink-0 animate-spin" />
            ) : null}
            <span className="line-clamp-2 sm:truncate">{describeJob(job)}</span>
          </p>
        </div>
        <div className="hidden text-right text-sm text-muted-foreground sm:block">
          <p className="text-foreground">{Math.round(progress * 100)}%</p>
          <p>
            {formatBytes(job.bytes)} of {formatBytes(job.total_bytes)}
          </p>
        </div>
        <div className="flex items-center gap-1">
          {job.status === "ready" && (
            <Button size="sm" nativeButton={false} render={<Link to="/review" />}>
              Review
            </Button>
          )}
          {stopped && !fetched && (
            <Button
              variant="ghost"
              size="icon"
              onClick={() => elsewhere.mutate(job.id)}
              disabled={elsewhere.isPending}
              aria-label="Try someone else"
              title="Search again and take the best copy from someone else"
            >
              {elsewhere.isPending ? <LoaderCircle className="animate-spin" /> : <UserRoundSearch />}
            </Button>
          )}
          {stopped && (
            <Button
              variant="ghost"
              size="icon"
              nativeButton={false}
              render={<Link to="/" search={{ q: [job.parent, job.title].filter(Boolean).join(" ") }} />}
              aria-label="Find another copy"
              title="Find another copy"
            >
              <Search />
            </Button>
          )}
          {job.waiting_for_slot !== null && job.waiting_for_slot > 1 && (
            <Button
              variant="ghost"
              size="icon"
              onClick={() => toggle.mutate({ id: job.id, action: "prioritise" })}
              disabled={toggle.isPending}
              aria-label="Start next"
              title="Start next"
            >
              <ArrowUpToLine />
            </Button>
          )}
          {removable && (running || (stopped && !fetched)) && (
            <Button
              variant="ghost"
              size="icon"
              onClick={() => toggle.mutate({ id: job.id, action: running ? "stop" : "resume" })}
              disabled={toggle.isPending}
              aria-label={running ? "Stop download" : "Resume download"}
              title={running ? "Stop, keeping what's arrived" : "Resume"}
            >
              {running ? <Pause /> : <Play />}
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon"
            className="hidden sm:inline-flex"
            onClick={() => setOpen(!open)}
            aria-expanded={open}
            aria-label={open ? "Hide files" : "Show files"}
          >
            <ChevronDown className={cn("transition-transform", open && "rotate-180")} />
          </Button>
          {removable && (
            <Button
              variant="ghost"
              size="icon"
              onClick={() => setConfirming(true)}
              aria-label="Delete"
              title="Delete"
            >
              <Trash2 />
            </Button>
          )}
        </div>
      </div>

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

      <div className="h-1 bg-muted/60" aria-hidden>
        <div
          className={cn(
            "h-full transition-[width] duration-500",
            job.status === "failed" ? "bg-destructive" : job.status === "ready" ? "bg-q-lossless" : "bg-primary",
          )}
          style={{ width: `${Math.max(progress * 100, running ? 1.5 : 0)}%` }}
        />
      </div>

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
