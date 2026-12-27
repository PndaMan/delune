import { ContextMenu } from "@base-ui/react/context-menu"
import { Folder } from "lucide-react"
import { memo } from "react"

import { Cover } from "@/components/cover"
import { SharerAvatar } from "@/components/source-marks"
import type { Candidate, DownloadJob } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import { jobForAlbum, jobForCandidate, useDownloads } from "@/lib/downloads"
import { coverStatus, holdsAlbum, libraryAlbumOf, type Ownership, ownership, useLibraryAlbum } from "@/lib/library"
import { formatBytes, formatRuntime, formatSpeed, plural } from "@/lib/format"
import { describeQuality, TIER_BG, TIER_TEXT, tierOf } from "@/lib/quality"
import { isSceneName } from "@/lib/track-name"
import { type LinkMatch, useLinkMatch } from "@/lib/tracklist"
import { cn } from "@/lib/utils"

type Props = {
  candidate: Candidate
  selected: boolean
  onOpen: () => void
  /** The copy itself, when a tap opens the library's album instead. */
  onOpenCopy: () => void
  onHover: () => void
}

/** Row height used by the virtualised list, per layout. */
export const ROW_HEIGHT = { desktop: 76, mobile: 96 }

export const ResultRow = memo(function ResultRow({ candidate: c, selected, onOpen, onOpenCopy, onHover }: Props) {
  const tier = tierOf(c.quality)
  const speed = formatSpeed(c.avg_speed)
  const artwork = useArtwork(c.parent, c.title)
  // Scene folder names are for machines; show the album they turned out to be.
  const resolved = isSceneName(c.title) ? artwork.data : undefined
  const title = resolved?.album ?? c.title
  const artist = resolved?.artist ?? c.parent
  const downloads = useDownloads()
  const jobs = downloads.data ?? []
  const exact = jobForCandidate(jobs, c)
  const sameAlbum = jobForAlbum(jobs, c)
  const library = useLibraryAlbum(c.parent, c.title)
  const owned = ownership(c, library.data)
  const status = coverStatus(exact ?? sameAlbum, owned)
  const linkMatch = useLinkMatch(c)
  // A download in flight says the most; after that, what the library holds beats job history.
  const job = exact ?? sameAlbum
  const badge =
    job && !(owned && job.status === "imported") ? <JobBadge exact={exact} sameAlbum={sameAlbum} /> : <LibraryBadge owned={owned} />
  // A copy of what the library has opens the library's album; the copy is a right-click or a
  // long press away (iOS: See this copy).
  const repeats = !job && libraryAlbumOf(c, library.data) !== null

  const row = (
    <button
      type="button"
      onClick={onOpen}
      onMouseMove={onHover}
      data-selected={selected || undefined}
      className={cn(
        "group relative h-full w-full rounded-xl text-left outline-none transition-colors",
        "hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring data-selected:bg-accent",
      )}
    >
      <span
        className={cn("absolute top-4 bottom-4 left-0 w-[3px] rounded-r-full opacity-70 group-data-selected:opacity-100", TIER_BG[tier])}
        aria-hidden
      />

      {/* Phones: an album card. One quality line for the whole folder. */}
      <span className="flex h-full items-center gap-4 pr-3 pl-4 md:hidden">
        <span className="relative shrink-0">
          <Cover src={artwork.data?.thumb} pending={artwork.isPending} status={status} alt="" className="size-[68px] rounded-xl" />
          <SharerAvatar username={c.username} className="-right-1 -bottom-1" />
        </span>
        <span className="min-w-0 flex-1">
          <span className="line-clamp-2 type-body leading-snug font-medium">{title}</span>
          <span className="block truncate type-footnote text-muted-foreground">{artist ?? c.username}</span>
          <span className="mt-1 flex items-center gap-3 type-footnote whitespace-nowrap">
            <span className={cn("font-semibold", TIER_TEXT[tier])}>{c.quality_label ?? "Unknown"}</span>
            <span className="text-muted-foreground">
              <MatchSummary match={linkMatch} fallback={plural(c.audio_files, "track")} />
            </span>
            <span className="ml-auto min-w-0 truncate">
              {exact || sameAlbum || owned ? (
                badge
              ) : c.free_slot ? (
                <span className="text-q-lossless">Ready</span>
              ) : (
                <span className="text-muted-foreground">{c.queue_length > 0 ? `${c.queue_length} ahead` : "Queued"}</span>
              )}
            </span>
          </span>
        </span>
      </span>

      {/* Desktop: a dense row with columns. */}
      <span className="hidden h-full grid-cols-[52px_112px_minmax(0,1fr)_84px_80px_84px_118px] items-center gap-x-4 pr-5 pl-3 md:grid">
        <span className="relative">
          <Cover src={artwork.data?.thumb} pending={artwork.isPending} status={status} alt="" className="size-[52px] rounded-lg shadow-[0_6px_16px_-8px_rgb(0_0_0/0.7)]" />
          <SharerAvatar username={c.username} className="-right-1.5 -bottom-1.5" />
        </span>
        <span className="min-w-0">
          <span
            className={cn("block truncate type-detail font-semibold", TIER_TEXT[tier])}
            title={describeQuality(c.quality)}
          >
            {c.quality_label ?? "Unknown"}
          </span>
          {c.mixed_quality && <span className="block truncate type-footnote text-muted-foreground">Mixed</span>}
        </span>
        <span className="min-w-0">
          <span className="flex min-w-0 items-center gap-2">
            <span className="truncate type-body font-medium">{title}</span>
            {badge}
          </span>
          <span className="block truncate type-footnote text-muted-foreground" title={`Shared by ${c.username}`}>
            {artist ?? c.username}
          </span>
        </span>
        <span className="type-detail text-muted-foreground">
          <MatchSummary match={linkMatch} fallback={plural(c.audio_files, "track")} />
        </span>
        <span className="type-detail text-muted-foreground">{formatRuntime(c.duration_secs) ?? "—"}</span>
        <span className="type-detail text-muted-foreground">{formatBytes(c.total_bytes)}</span>
        <span>
          {c.free_slot ? (
            <span className="flex items-center gap-2 type-detail text-q-lossless">
              <span className="size-1.5 rounded-full bg-q-lossless" aria-hidden />
              Ready
            </span>
          ) : (
            <span className="type-detail text-muted-foreground">
              {c.queue_length > 0 ? `${c.queue_length} ahead` : "Queued"}
            </span>
          )}
          {speed && <span className="block type-footnote text-tertiary-foreground">{speed}</span>}
        </span>
      </span>
    </button>
  )
  if (!repeats) return row
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger render={row} />
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="isolate z-50 outline-none">
          <ContextMenu.Popup className="z-50 min-w-40 rounded-lg bg-popover p-1 text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-none">
            <ContextMenu.Item
              onClick={onOpenCopy}
              className="flex cursor-default items-center gap-2 rounded-md px-2 py-1 type-detail outline-hidden select-none focus:bg-accent focus:text-accent-foreground [&_svg]:size-4"
            >
              <Folder /> See this copy
            </ContextMenu.Item>
          </ContextMenu.Popup>
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  )
})

/** Tracks, or for a pasted link, how well this folder matches it: nothing until it's compared. */
function MatchSummary({ match, fallback }: { match: LinkMatch | null | undefined; fallback: string }) {
  if (match === undefined) return null
  if (!match) return <>{fallback}</>
  if (match.kind === "track") {
    return match.file ? <span className="whitespace-nowrap text-q-lossless">Has track</span> : <span className="text-tertiary-foreground">{fallback}</span>
  }
  if (match.matched === match.total) return <span className="whitespace-nowrap text-q-lossless" title="Every track on the linked release is here">{match.total} tracks</span>
  return (
    <span className={match.matched === 0 ? "text-tertiary-foreground" : undefined}>
      {match.matched} of {match.total}
    </span>
  )
}

function LibraryBadge({ owned }: { owned: Ownership | null }) {
  if (!owned) return null
  const whole = holdsAlbum(owned)
  const title = whole
    ? "Already in your library"
    : `Your library has ${owned.owned} of these tracks. Missing: ${[...owned.missing].slice(0, 6).join(", ")}${owned.missing.size > 6 ? "…" : ""}`
  return (
    <span
      title={title}
      className={cn(
        "shrink-0 type-footnote font-medium whitespace-nowrap",
        // Quiet, as Apple Music's "Added": whether it could start doesn't matter, the library has it.
        whole ? "text-muted-foreground" : "text-warning",
      )}
    >
      {whole ? "In library" : `${owned.missing.size} missing`}
    </span>
  )
}

function JobBadge({ exact, sameAlbum }: { exact?: DownloadJob; sameAlbum?: DownloadJob }) {
  const job = exact ?? sameAlbum
  // Someone else's copy failing says nothing about this one.
  if (!job || (!exact && job.status === "failed")) return null
  const pct = job.total_bytes ? Math.round((job.bytes / job.total_bytes) * 100) : 0
  // Another person's copy of the same album says where that one is, in the same words.
  const label =
    job.status === "imported"
      ? "Imported"
      : job.status === "ready"
        ? "In review"
        : job.status === "failed"
          ? "Failed"
          : exact
            ? `${pct}%`
            : "Downloading"
  const title = !exact ? "You're already downloading a copy of this album from someone else" : undefined
  const tone =
    job.status === "imported" || job.status === "ready"
      ? "text-q-lossless"
      : job.status === "failed"
        ? "text-destructive"
        : "text-muted-foreground"
  return (
    <span title={title} className={cn("shrink-0 type-footnote font-medium whitespace-nowrap", tone)}>
      {exact && job.status !== "imported" && job.status !== "ready" && job.status !== "failed" ? (
        <span className="hidden md:inline">Downloading </span>
      ) : null}
      {label}
    </span>
  )
}
