import { Dialog } from "@base-ui/react/dialog"
import { Link, useNavigate } from "@tanstack/react-router"
import {
  ArrowDownToLine,
  Check,
  ChevronLeft,
  CircleCheck,
  Ellipsis,
  Eye,
  EyeOff,
  FileImage,
  File as FileIcon,
  FolderDown,
  Info,
  ListChecks,
  ListPlus,
  LoaderCircle,
  MessageSquarePlus,
  Medal,
  TriangleAlert,
  UserRound,
  UserRoundCheck,
  UserRoundPlus,
  X,
} from "lucide-react"
import { useEffect, useLayoutEffect, useRef, useState } from "react"

import { Cover } from "@/components/cover"
import { useAlbumFollow, useArtistFollow } from "@/components/follow-button"
import { useMusicViews } from "@/components/music-views"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { errorText, type Candidate, type CandidateFile, type PeerHistory } from "@/lib/api"
import { useAccentColour, useArtwork } from "@/lib/artwork"
import { describeJob, jobForCandidate, useDownloads, useStartDownload } from "@/lib/downloads"
import { coverStatus, type LibraryMatch, type Ownership, ownership, useLibraryAlbum } from "@/lib/library"
import { formatBytes, formatRuntime, formatSpeed, formatTrackTime, plural } from "@/lib/format"
import { describeQuality, isRepeat, TIER_TEXT, tierOf } from "@/lib/quality"
import { albumFromFolder, artistFromFolder, parseTrackName } from "@/lib/track-name"
import { matchLink, useResolved } from "@/lib/tracklist"
import { useHiddenUsers } from "@/lib/hidden-users"
import { huntLabel, huntRequest, useHuntFor, useStartHunt } from "@/lib/hunts"
import { REQUEST_STATUS, useCreateRequest, useRequests } from "@/lib/requests"
import { useBack } from "@/lib/back"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"

type Props = {
  candidate: Candidate | null
  onClose: () => void
}

/**
 * A release, large: artwork, facts and Download on the left, every track on the
 * right. On desktop it's laid out to fit the window without scrolling; long
 * tracklists flow into more columns instead. Phones stack it in the same order.
 */
export function ReleaseModal({ candidate, onClose }: Props) {
  return (
    <Dialog.Root open={candidate !== null} onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-scrim backdrop-blur-md transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <Dialog.Popup
          className={cn(
            "fixed inset-0 z-50 m-auto flex h-[100dvh] w-full flex-col overflow-hidden bg-card outline-none",
            "sm:h-[min(90dvh,860px)] sm:w-[min(94vw,1280px)] sm:rounded-3xl sm:border sm:shadow-[0_40px_120px_-20px_rgb(0_0_0/0.8)]",
            "transition-[opacity,scale] duration-200 ease-out data-ending-style:scale-[0.97] data-ending-style:opacity-0 data-starting-style:scale-[0.97] data-starting-style:opacity-0",
          )}
        >
          {candidate && <ReleaseDetail candidate={candidate} />}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

/**
 * A release as a page pushed over the search it came from: the same layout, with
 * back at the top left (and Escape) instead of a close button. It's content you
 * drill into, so it's a push, as on the iPhone.
 */
export function ReleasePage({
  candidate,
  parent,
}: {
  candidate: Candidate
  parent: { to: string; label: string; search?: Record<string, unknown> }
}) {
  const back = useBack(parent)
  const { go } = back
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented && document.activeElement?.closest("[role=menu]") == null) go()
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [go])
  return (
    <div className="mx-auto w-full max-w-[1280px] lg:h-[calc(100dvh-var(--chrome-top)-var(--chrome-bottom))]">
      <ReleaseDetail candidate={candidate} back={back} />
    </div>
  )
}

function DialogDescription(props: React.ComponentProps<"div">) {
  return <Dialog.Description {...props} render={<div />} />
}

/** Phones scroll the whole sheet; the scrollbar only appears while scrolling. */
const sheetScroll = "overflow-y-auto scrollbar-themed"

function ReleaseDetail({
  candidate: c,
  back,
}: {
  candidate: Candidate
  /** As a page: the back button, in place of the sheet's close. */
  back?: { label: string; go: () => void }
}) {
  const artwork = useArtwork(c.parent, c.title)
  const accent = useAccentColour(artwork.data?.thumb)
  const audio = c.files.filter((f) => f.audio)
  const library = useLibraryAlbum(c.parent, c.title)
  const owned = ownership(c, library.data)
  const downloads = useDownloads()
  const status = coverStatus(jobForCandidate(downloads.data ?? [], c), owned)
  const linkMatch = matchLink(c, useResolved())
  const linkedTrack = linkMatch?.kind === "track" ? linkMatch.file : undefined
  // Every track is picked by default, except those the library already has when it
  // has only some of them; untick any you don't want.
  const [choice, setExcluded] = useState<Set<string> | null>(null)
  const alreadyHave =
    owned && !owned.complete && owned.owned > 0
      ? new Set(audio.filter((f) => !owned.missing.has(f.name)).map((f) => f.path))
      : new Set<string>()
  const excluded = choice ?? alreadyHave
  const toggle = (path: string) =>
    setExcluded((current) => {
      const next = new Set(current ?? alreadyHave)
      if (next.has(path)) next.delete(path)
      else next.add(path)
      return next
    })
  const picked = excluded.size ? audio.filter((f) => !excluded.has(f.path)) : null
  const artist = artwork.data?.artist ?? c.parent
  // A page's heading is the page's own; a sheet's names the dialog.
  const Title = back ? "h1" : Dialog.Title
  const Description = back ? "div" : DialogDescription

  return (
    <div
      className={cn(
        "relative flex h-full min-h-0 flex-col lg:grid lg:grid-cols-[minmax(320px,36%)_minmax(0,1fr)] lg:overflow-hidden",
        sheetScroll,
      )}
    >
      <div
        className="pointer-events-none absolute inset-y-0 left-0 w-full lg:w-[36%]"
        style={{
          background: `radial-gradient(90% 55% at 30% 12%, ${accent ?? "var(--primary)"} 0%, transparent 70%)`,
          opacity: accent ? 0.3 : 0.12,
        }}
        aria-hidden
      />

      {back ? (
        <button
          type="button"
          onClick={back.go}
          className="absolute top-2 left-3 z-10 inline-flex min-h-11 max-w-[60%] items-center gap-0.5 rounded-lg pr-2 type-body text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring sm:left-7 lg:top-4"
        >
          <ChevronLeft className="size-5 shrink-0" />
          <span className="truncate">{back.label}</span>
        </button>
      ) : (
        <Dialog.Close
          className="absolute top-4 right-4 z-10 flex size-10 items-center justify-center rounded-full bg-background/60 text-muted-foreground backdrop-blur transition-colors outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          aria-label="Close"
        >
          <X className="size-5" />
        </Dialog.Close>
      )}

      <aside
        className={cn(
          "relative flex shrink-0 flex-col items-center px-page pt-14 pb-8 text-center sm:px-9 lg:min-h-0 lg:shrink lg:items-start lg:pb-8 lg:text-left lg:border-r",
          back ? "lg:pt-16" : "lg:pt-9",
        )}
      >
        <Cover
          src={artwork.data?.cover}
          preview={artwork.data?.thumb}
          eager
          pending={artwork.isPending}
          status={status}
          alt={artwork.data ? `${artwork.data.album} cover` : ""}
          className="aspect-square w-[min(100%,300px)] shrink-0 rounded-2xl shadow-[0_24px_60px_-24px_rgb(0_0_0/0.9)] lg:w-[min(100%,44vh,420px)]"
        />
        <Title className="mt-group line-clamp-2 w-full type-title text-balance break-words">
          {artwork.data?.album ?? c.title}
        </Title>
        <Description className="mt-1 w-full truncate type-headline font-normal text-muted-foreground">
          {artist ? (
            <Link
              to="/artist/$name"
              params={{ name: artist }}
              className="underline-offset-4 hover:text-foreground hover:underline"
            >
              {artist}
            </Link>
          ) : (
            <span className="text-muted-foreground">Unknown artist</span>
          )}
        </Description>
        <Facts candidate={c} owned={owned} />

        {/* Apple Music's order: cover, title, facts, then the one action, then the tracks. */}
        <div className="mt-group w-full">
          <DownloadAction
            candidate={c}
            title={artwork.data?.album ?? albumFromFolder(c.title)}
            owned={owned}
            library={library.data}
            picked={picked}
            onPickAll={() => setExcluded(new Set())}
          />
        </div>
      </aside>

      <section className="relative flex shrink-0 flex-col px-2 pb-6 lg:min-h-0 lg:shrink sm:px-6 lg:pt-18">
        <Tracklist
          files={audio}
          owned={owned}
          highlight={linkedTrack?.path}
          excluded={excluded}
          onToggle={toggle}
          artist={artwork.data?.artist ?? artistFromFolder(c.parent)}
          album={artwork.data?.album ?? albumFromFolder(c.title)}
          mixed={c.mixed_quality}
        />
      </section>

    </div>
  )
}

/** A track row: 44 on a phone (one tap target per row), 40 in the desktop columns. */
const ROW_HEIGHT = 44
const ROW_HEIGHT_WIDE = 40
const MIN_COLUMN_WIDTH = 330

/**
 * Tracks flow down and then across into as many columns as fit, so a 30-track
 * album shows at once instead of scrolling. Only beyond what fits in the widest
 * layout does it scroll, quietly, with a fade at the bottom.
 */
function Tracklist({
  files,
  owned,
  highlight,
  excluded,
  onToggle,
  artist,
  album,
  mixed,
}: {
  files: CandidateFile[]
  owned: Ownership | null
  highlight?: string
  excluded: Set<string>
  onToggle: (path: string) => void
  artist: string | null
  album: string
  /** Files differ in quality: say each one's. */
  mixed: boolean
}) {
  const views = useMusicViews()
  const box = useRef<HTMLDivElement>(null)
  const [layout, setLayout] = useState({ columns: 1, rows: files.length, overflow: false, height: ROW_HEIGHT })

  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const measure = () => {
      const wide = window.matchMedia("(min-width: 1024px)").matches
      if (!wide) return setLayout({ columns: 1, rows: files.length, overflow: false, height: ROW_HEIGHT })
      const rowsThatFit = Math.max(4, Math.floor(el.clientHeight / ROW_HEIGHT_WIDE))
      const maxColumns = Math.max(1, Math.min(3, Math.floor(el.clientWidth / MIN_COLUMN_WIDTH)))
      const columns = Math.min(maxColumns, Math.max(1, Math.ceil(files.length / rowsThatFit)))
      const rows = Math.ceil(files.length / columns)
      setLayout({ columns, rows, overflow: rows > rowsThatFit, height: ROW_HEIGHT_WIDE })
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    return () => observer.disconnect()
  }, [files.length])

  const compact = layout.columns > 1

  return (
    <div
      ref={box}
      className={cn(
        "relative lg:min-h-0 lg:flex-1",
        // Desktop: this is the only part of the release view that scrolls.
        "lg:overflow-y-auto lg:pr-1 scrollbar-themed",
        layout.overflow && "lg:[mask-image:linear-gradient(to_bottom,black_94%,transparent)]",
      )}
    >
      <ol
        className="grid gap-x-4"
        style={{
          gridAutoFlow: "column",
          gridTemplateColumns: `repeat(${layout.columns}, minmax(0, 1fr))`,
          gridTemplateRows: `repeat(${layout.rows}, ${layout.height}px)`,
        }}
      >
        {files.map((file, i) => {
          const { position, title, extension } = parseTrackName(file.name)
          const have = owned !== null && !owned.missing.has(file.name)
          const on = !excluded.has(file.path)
          return (
            <li
              key={file.path}
              onClick={() => onToggle(file.path)}
              className={cn(
                "group grid cursor-pointer grid-cols-[20px_26px_minmax(0,1fr)_auto] items-center gap-x-3 rounded-lg px-3 transition-colors select-none hover:bg-accent/50",
                file.path === highlight && "bg-primary/12 ring-1 ring-primary/30 ring-inset",
                !on && "text-tertiary-foreground *:text-tertiary-foreground",
              )}
              title={have ? `${file.name} (already in your library)` : file.name}
            >
              <span
                role="checkbox"
                aria-checked={on}
                aria-label={`Download ${title}`}
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === " " || e.key === "Enter") {
                    e.preventDefault()
                    onToggle(file.path)
                  }
                }}
                className={cn(
                  "flex size-[18px] items-center justify-center rounded-md border transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  on ? "border-primary bg-primary text-primary-foreground" : "border-tertiary-foreground",
                )}
              >
                {on && <Check className="size-3" strokeWidth={3} />}
              </span>
              <span className="text-right type-footnote text-tertiary-foreground">{position ?? i + 1}</span>
              <span className={cn("flex min-w-0 items-center gap-2 type-detail", have && "text-muted-foreground")}>
                <span className="truncate">{title}</span>
                {have && <CircleCheck className="size-3.5 shrink-0 text-q-lossless" aria-label="In your library" />}
                {owned && !have && (
                  <span className="shrink-0 type-footnote font-medium text-warning">Missing</span>
                )}
              </span>
              <span className="flex items-center gap-3 type-footnote text-muted-foreground">
                {mixed && !compact && (
                  <span className={cn("hidden sm:inline", TIER_TEXT[tierOf(file.quality)])}>
                    {file.quality_label ?? extension.toUpperCase()}
                  </span>
                )}
                <span className="w-9 text-right">{formatTrackTime(file.duration_secs)}</span>
                <button
                  type="button"
                  aria-label={`About ${title}`}
                  title="Words and details"
                  onClick={(e) => {
                    e.stopPropagation()
                    views.openTrack({ artist, title, album, durationSecs: file.duration_secs })
                  }}
                  className="rounded-md p-1 text-tertiary-foreground opacity-0 outline-none transition-opacity group-hover:opacity-100 [@media(hover:none)]:opacity-100 hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <Info className="size-3.5" />
                </button>
              </span>
            </li>
          )
        })}
      </ol>
    </div>
  )
}

/**
 * The one facts line: quality, length, size, whether it can start now, and what the
 * library already has. Who shares it and how fast sit under the menu.
 */
function Facts({ candidate: c, owned }: { candidate: Candidate; owned: Ownership | null }) {
  const tier = tierOf(c.quality)
  const total = owned ? owned.owned + owned.missing.size : 0
  return (
    <p className="mt-2 w-full type-detail text-muted-foreground">
      <span
        className={cn("font-semibold", TIER_TEXT[tier])}
        title={c.mixed_quality ? "Not every file is this quality; this is the lowest" : describeQuality(c.quality)}
      >
        {c.quality_label ?? "Unknown quality"}
        {c.mixed_quality && " or better"}
      </span>
      {[formatRuntime(c.duration_secs), formatBytes(c.total_bytes)]
        .filter(Boolean)
        .map((part) => `, ${part}`)
        .join("")}
      {", "}
      <span className={cn(c.free_slot && "text-q-lossless")}>
        {c.free_slot ? "Ready" : c.queue_length > 0 ? `${c.queue_length} ahead` : "Queued"}
      </span>
      {owned && (
        <span className={owned.complete ? "text-q-lossless" : "text-warning"}>
          {", "}
          {owned.complete ? "In library" : `${owned.owned} of ${total} in library`}
        </span>
      )}
      {c.peer && <TrackRecord peer={c.peer} username={c.username} />}
    </p>
  )
}

function DownloadAction({
  candidate,
  title,
  owned,
  library,
  picked,
  onPickAll,
}: {
  candidate: Candidate
  title: string
  owned: Ownership | null
  library: LibraryMatch | undefined
  /** The tracks chosen, when not all of them are. */
  picked: CandidateFile[] | null
  onPickAll: () => void
}) {
  const [confirming, setConfirming] = useState<CandidateFile[] | "folder" | null>(null)
  const start = useStartDownload()
  const match = matchLink(candidate, useResolved())
  const track = match?.kind === "track" ? match.file : undefined
  // A pasted track link downloads just that track, with the folder's artwork.
  const extras = candidate.files.filter((f) => !f.audio)
  const trackFiles = picked
    ? [...picked, ...extras]
    : track
      ? [track, ...extras.filter((f) => /\.(jpe?g|png|webp)$/i.test(f.name))]
      : undefined
  const begin = (files: CandidateFile[] | undefined) => {
    const alreadyOwned = picked
      ? owned !== null && picked.every((f) => !owned.missing.has(f.name))
      : files
        ? owned !== null && !!track && !owned.missing.has(track.name)
        : owned?.complete
    // Ask first only when this copy is no better than the library's; a better one is an upgrade.
    if (alreadyOwned && isRepeat(library?.quality, candidate.quality)) return setConfirming(files ?? "folder")
    start.mutate({ candidate, files })
  }
  const downloads = useDownloads()
  const job = jobForCandidate(downloads.data ?? [], candidate)
  const me = useMe()
  const menu = (
    <ReleaseMenu
      candidate={candidate}
      onPickAll={picked ? onPickAll : undefined}
      onWholeFolder={!picked && track && candidate.audio_files > 1 ? () => begin(undefined) : undefined}
    />
  )

  if (job) {
    const progress = job.total_bytes ? Math.round((job.bytes / job.total_bytes) * 100) : 0
    const done = job.status === "ready" || job.status === "imported"
    return (
      <div className="flex items-center gap-2 text-left">
      <div className="min-w-0 flex-1 py-1">
        <div className="flex items-center gap-3">
          {done ? (
            <Check className="size-4 text-q-lossless" />
          ) : (
            <Spinner className="size-4 text-muted-foreground" />
          )}
          <p className="min-w-0 flex-1 truncate type-detail">{describeJob(job)}</p>
          <Button
            variant="outline"
            size="sm"
            nativeButton={false}
            render={<Link to={job.status === "ready" || job.status === "imported" ? "/review" : "/downloads"} />}
          >
            {job.status === "ready" ? "Review" : job.status === "imported" ? "Done" : "Progress"}
          </Button>
        </div>
        {!done && (
          <div className="mt-3 h-1 overflow-hidden rounded-full bg-muted">
            <div
              className="h-full bg-foreground transition-[width] duration-500"
              style={{ width: `${Math.max(progress, 2)}%` }}
            />
          </div>
        )}
      </div>
      {menu}
      </div>
    )
  }

  // People who can't download ask someone who manages delune instead.
  if (!me.permissions.download) {
    return (
      <div className="flex items-end gap-2">
        <div className="min-w-0 flex-1">
          <RequestAction candidate={candidate} files={trackFiles} picked={picked} />
        </div>
        {menu}
      </div>
    )
  }

  // Owning every track already: ask once before fetching a second copy.
  if (confirming) {
    return (
      <div className="rounded-xl border border-warning/40 bg-warning/10 px-4 py-3">
        <p className="truncate type-body font-semibold">{title}</p>
        <p className="type-detail text-muted-foreground">
          {library?.quality_label ? `In library, ${library.quality_label}` : "In library"}
        </p>
        <div className="mt-3 flex gap-2">
          <Button
            className="h-10 flex-1 rounded-lg"
            onClick={() => {
              setConfirming(null)
              start.mutate({ candidate, files: confirming === "folder" ? undefined : confirming })
            }}
          >
            Download anyway
          </Button>
          <Button variant="outline" className="h-10 flex-1 rounded-lg" onClick={() => setConfirming(null)}>
            Cancel
          </Button>
        </div>
      </div>
    )
  }

  return (
    <div>
      <div className="flex gap-2">
        <Button
          size="lg"
          variant={owned?.complete && !track && !picked ? "outline" : "default"}
          className="h-12 min-w-0 flex-1 rounded-xl type-body font-semibold"
          disabled={start.isPending || picked?.length === 0}
          onClick={() => begin(trackFiles)}
        >
          {start.isPending ? <Spinner /> : <ArrowDownToLine />}
          <span className="truncate">
            {picked
              ? picked.length === 0
                ? "Pick a track"
                : `Download ${picked.length} of ${candidate.audio_files}`
              : track
                ? `Download “${parseTrackName(track.name).title}”`
                : "Download"}
          </span>
        </Button>
        {menu}
      </div>
      {start.isError && (
        <p className="mt-2 text-center type-footnote text-destructive" role="alert">
          {errorText(start.error)}
        </p>
      )}
    </div>
  )
}

/** Ask for this copy, for someone who manages delune to approve. */
function RequestAction({
  candidate,
  files,
  picked,
}: {
  candidate: Candidate
  files: CandidateFile[] | undefined
  picked: CandidateFile[] | null
}) {
  const me = useMe()
  const artwork = useArtwork(candidate.parent, candidate.title)
  const resolved = useResolved()
  const requests = useRequests()
  const create = useCreateRequest()
  const [note, setNote] = useState("")
  const existing = (requests.data ?? []).find(
    (r) =>
      r.requested_by === me.username &&
      r.download?.username === candidate.username &&
      r.download.folder === candidate.folder &&
      r.status !== "declined",
  )

  if (!me.permissions.request) {
    return (
      <p className="py-3 type-detail text-muted-foreground">
        Downloading isn't on for your account.
      </p>
    )
  }
  if (existing) {
    return (
      <div className="flex items-center gap-3 py-1 text-left">
        <Check className="size-4 text-q-lossless" />
        <p className="min-w-0 flex-1 type-detail">{REQUEST_STATUS[existing.status]}</p>
        <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/downloads" />}>
          Requests
        </Button>
      </div>
    )
  }

  const title = artwork.data?.album ?? candidate.title
  const artist = artwork.data?.artist ?? candidate.parent
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        create.mutate({
          title,
          artist,
          query: resolved?.query ?? [artist, title].filter(Boolean).join(" "),
          link: null,
          download: {
            username: candidate.username,
            folder: candidate.folder,
            title: candidate.title,
            parent: candidate.parent,
            files: (files ?? candidate.files).map((f) => ({ path: f.path, size: f.size })),
          },
          quality_label: candidate.quality_label,
          note: note.trim() || null,
          cover: artwork.data?.cover ?? null,
        })
      }}
    >
      <input
        value={note}
        onChange={(e) => setNote(e.target.value)}
        placeholder="Add a note (optional)"
        aria-label="Note"
        maxLength={500}
        className="mb-2 h-11 w-full rounded-xl border bg-background/50 px-4 type-detail outline-none focus:border-primary/50"
      />
      <Button
        type="submit"
        size="lg"
        className="h-12 w-full rounded-xl type-body font-semibold"
        disabled={create.isPending || picked?.length === 0}
      >
        {create.isPending ? <Spinner /> : <MessageSquarePlus />}
        {picked ? `Request ${plural(picked.length, "track")}` : "Request this album"}
      </Button>
      {create.isError && (
        <p className="mt-2 text-center type-footnote text-destructive" role="alert">
          {errorText(create.error)}
        </p>
      )}
    </form>
  )
}

/**
 * Everything but Download: the rest of the picks, the best copy from anyone, following,
 * who shares this copy and what else is in the folder.
 */
function ReleaseMenu({
  candidate: c,
  onPickAll,
  onWholeFolder,
}: {
  candidate: Candidate
  onPickAll?: () => void
  onWholeFolder?: () => void
}) {
  const me = useMe()
  const navigate = useNavigate()
  const artwork = useArtwork(c.parent, c.title)
  const artist = artwork.data?.artist ?? artistFromFolder(c.parent)
  const album = artwork.data?.album ?? albumFromFolder(c.title)
  const { hidden, hide, unhide } = useHiddenUsers()
  const isHidden = hidden.includes(c.username)
  const artistFollow = useArtistFollow(artist ?? "")
  const albumFollow = useAlbumFollow(artist ?? "", album)
  const hunt = useHuntFor(artist, album)
  const startHunt = useStartHunt()
  const canFollow = !!artist && me.permissions.download && me.permissions.search
  const others = c.files.filter((f) => !f.audio)
  const speed = formatSpeed(c.avg_speed)

  const getBest = () => {
    if (!artist) return
    startHunt.mutate(huntRequest({ artist, album, cover: artwork.data?.cover ?? null }), {
      onError: (error) => toast(errorText(error), "error"),
    })
  }
  const toggleArtist = () => {
    if (artistFollow.following) return artistFollow.unfollow.mutate(artistFollow.following)
    artistFollow.follow.mutate()
    toast(`Following ${artist}`)
  }
  const toggleAlbum = () => {
    if (albumFollow.following) return albumFollow.unfollow.mutate(albumFollow.following)
    albumFollow.follow.mutate()
    toast(`Keeping ${album} complete`)
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label="More"
        className="flex size-12 shrink-0 items-center justify-center rounded-xl border bg-background/40 text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Ellipsis className="size-5" />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        side="top"
        align="end"
        sideOffset={8}
        className="w-72 p-2 [&_[role=menuitem]]:gap-3 [&_[role=menuitem]]:px-3 [&_[role=menuitem]]:py-2 [&_[role=menuitem]]:type-detail"
      >
        {onPickAll && (
          <DropdownMenuItem onClick={onPickAll}>
            <ListChecks /> Every track
          </DropdownMenuItem>
        )}
        {onWholeFolder && (
          <DropdownMenuItem onClick={onWholeFolder}>
            <FolderDown /> Whole folder, {plural(c.audio_files, "track")}
          </DropdownMenuItem>
        )}
        {canFollow && (
          <>
            {hunt ? (
              <DropdownMenuItem
                onClick={() => void navigate({ to: hunt.status === "review" ? "/review" : "/downloads" })}
              >
                <LoaderCircle /> {huntLabel(hunt)}
              </DropdownMenuItem>
            ) : (
              <DropdownMenuItem onClick={getBest} disabled={startHunt.isPending}>
                <Medal /> Get best copy
              </DropdownMenuItem>
            )}
            <DropdownMenuItem onClick={toggleArtist} closeOnClick={false}>
              {artistFollow.following ? <UserRoundCheck /> : <UserRoundPlus />}
              {artistFollow.following ? "Following artist" : "Follow artist"}
            </DropdownMenuItem>
            <DropdownMenuItem onClick={toggleAlbum} closeOnClick={false}>
              {albumFollow.following ? <ListChecks /> : <ListPlus />}
              {albumFollow.following ? "Keeping album complete" : "Keep album complete"}
            </DropdownMenuItem>
            <DropdownMenuSeparator />
          </>
        )}
        <DropdownMenuItem
          onClick={() => void navigate({ to: "/soulseek/users/$username", params: { username: c.username } })}
        >
          <UserRound />
          <span className="min-w-0 flex-1 truncate">{c.username}</span>
          {speed && <span className="type-footnote text-muted-foreground">{speed}</span>}
        </DropdownMenuItem>
        <DropdownMenuItem
          onClick={() => {
            if (isHidden) return unhide(c.username)
            hide(c.username)
            toast(`Hiding ${c.username}`, "info", { label: "Undo", run: () => unhide(c.username) })
          }}
        >
          {isHidden ? <Eye /> : <EyeOff />}
          {isHidden ? `Show ${c.username}` : `Hide ${c.username}`}
        </DropdownMenuItem>
        {others.length > 0 && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuGroup>
              {others.map((f) => (
                <DropdownMenuItem key={f.path} disabled title={f.path}>
                  {/\.(jpe?g|png|webp|gif)$/i.test(f.name) ? <FileImage /> : <FileIcon />}
                  <span className="min-w-0 flex-1 truncate">{f.name}</span>
                  <span className="type-footnote text-muted-foreground">{formatBytes(f.size)}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuGroup>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** A warning mark when most downloads from this person failed before. */
function TrackRecord({ peer, username }: { peer: PeerHistory; username: string }) {
  const total = peer.files_done + peer.files_failed
  if (peer.files_failed <= peer.files_done) return null
  const why = `Most downloads from ${username} failed before (${peer.files_failed} of ${total} files)`
  return (
    <span role="img" aria-label={why} title={why} className="ml-2 inline-block align-[-3px] text-destructive">
      <TriangleAlert className="size-4" />
    </span>
  )
}
