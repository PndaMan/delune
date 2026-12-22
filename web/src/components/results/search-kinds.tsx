import { Link } from "@tanstack/react-router"
import { ChevronRight, Disc3, Layers, Mic2, Music2 } from "lucide-react"
import { memo, useMemo } from "react"

import { AlbumTile, ArtistTile, TileGrid, TileRow, TileRowItem } from "@/components/album-tile"
import { Cover } from "@/components/cover"
import { EmptyLine } from "@/components/empty-state"
import { SectionHeader } from "@/components/section-header"
import { Button } from "@/components/ui/button"
import { CatalogueMark } from "@/components/source-marks"
import type { Candidate } from "@/lib/api"
import { useArtwork } from "@/lib/artwork"
import { formatBytes, formatSpeed, plural } from "@/lib/format"
import { type AlbumHit, type ArtistHit, useArtist } from "@/lib/music"
import type { TrackHit } from "@/lib/search-kinds"
import { TIER_TEXT, tierOf } from "@/lib/quality"
import { isSceneName } from "@/lib/track-name"
import { cn } from "@/lib/utils"

export type SearchKind = "all" | "artists" | "albums" | "tracks"

const KINDS: { id: SearchKind; label: string; icon: typeof Music2 }[] = [
  { id: "all", label: "All", icon: Layers },
  { id: "artists", label: "Artists", icon: Mic2 },
  { id: "albums", label: "Albums", icon: Disc3 },
  { id: "tracks", label: "Tracks", icon: Music2 },
]

export function KindToggle({
  kind,
  onKind,
  counts,
}: {
  kind: SearchKind
  onKind: (kind: SearchKind) => void
  counts: Partial<Record<SearchKind, number>>
}) {
  return (
    <div
      role="tablist"
      aria-label="What to show"
      className="-mx-1 flex gap-2 overflow-x-auto px-1 pb-1 [scrollbar-width:none]"
    >
      {KINDS.map(({ id, label, icon: Icon }) => {
        const active = kind === id
        const count = counts[id]
        return (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onKind(id)}
            className={cn(
              "flex h-9 shrink-0 items-center gap-2 rounded-full border px-3 type-detail font-medium outline-none transition-colors sm:px-4",
              "focus-visible:ring-2 focus-visible:ring-ring",
              active
                ? "border-transparent bg-foreground text-background"
                : "border-border text-muted-foreground hover:text-foreground",
            )}
          >
            <Icon className="size-4 max-sm:hidden" />
            {label}
            {count !== undefined && id !== "all" && (
              <span className={cn("font-normal tabular-nums", !active && "text-tertiary-foreground")}>{count}</span>
            )}
          </button>
        )
      })}
    </div>
  )
}

/** The artist a search names, up top: their picture, and the way to their page. */
export function ArtistBubble({ artist }: { artist: ArtistHit }) {
  // Found through an album: look the artist up for their picture.
  const info = useArtist(artist.picture ? "" : artist.name)
  const picture = artist.picture ?? info.data?.picture
  return (
    <Link
      to="/artist/$name"
      params={{ name: artist.name }}
      className="group flex w-fit max-w-full items-center gap-4 rounded-full pr-4 outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <Cover
        src={picture ?? undefined}
        pending={!artist.picture && info.isPending}
        alt=""
        className="size-14 shrink-0 rounded-full shadow-md"
      />
      <span className="min-w-0 truncate type-headline font-semibold group-hover:underline">{artist.name}</span>
    </Link>
  )
}

/** Every artist the search could mean. */
export function ArtistGrid({ artists }: { artists: ArtistHit[] }) {
  if (!artists.length) return <EmptyLine>No artists</EmptyLine>
  return (
    <TileGrid>
      {artists.map((artist) => (
        <li key={artist.name} className="min-w-0">
          <ArtistTile name={artist.name} picture={artist.picture} />
        </li>
      ))}
    </TileGrid>
  )
}

/** Albums from Deezer: what exists, opened with its tracklist, whoever shares it. */
export function AlbumStrip({ albums, title }: { albums: AlbumHit[]; title: string }) {
  if (!albums.length) return null
  return (
    <section>
      <SectionHeader title={title} />
      <TileRow className="sm:-mx-10 sm:scroll-px-10 sm:px-10">
        {albums.map((album) => (
          <TileRowItem key={`${album.artist}${album.title}`}>
            <AlbumTile
              artist={album.artist}
              title={album.title}
              cover={album.cover}
              detail={[album.artist, album.year].filter(Boolean).join(", ")}
              badge={<CatalogueMark />}
            />
          </TileRowItem>
        ))}
      </TileRow>
    </section>
  )
}

/** Songs, one row per person sharing them. */
export function TrackList({
  hits,
  onOpen,
  limit,
  onMore,
}: {
  hits: TrackHit[]
  onOpen: (candidate: Candidate) => void
  limit?: number
  onMore?: () => void
}) {
  const shown = useMemo(() => (limit ? hits.slice(0, limit) : hits), [hits, limit])
  if (!hits.length) {
    return (
      <p className="px-1 py-10 text-muted-foreground">
        No songs
      </p>
    )
  }
  return (
    <div>
      <ul className="-mx-3 divide-y divide-border/60">
        {shown.map((hit) => (
          <TrackRow key={hit.id} hit={hit} onOpen={onOpen} />
        ))}
      </ul>
      {onMore && limit && hits.length > limit && (
        <Button variant="outline" size="sm" onClick={onMore} className="mt-3">
          All {plural(hits.length, "copy", "copies")} of these songs <ChevronRight />
        </Button>
      )}
    </div>
  )
}

const TrackRow = memo(function TrackRow({ hit, onOpen }: { hit: TrackHit; onOpen: (c: Candidate) => void }) {
  const { album, file } = hit
  const artwork = useArtwork(album.parent, album.title)
  const where =
    isSceneName(album.title) && artwork.data ? [artwork.data.artist, artwork.data.album] : [album.parent, album.title]
  const tier = tierOf(file.quality)
  const speed = formatSpeed(album.avg_speed)
  return (
    <li>
      <button
        type="button"
        onClick={() => onOpen(hit.candidate)}
        className="flex w-full items-center gap-3 px-3 py-3 text-left outline-none transition-colors hover:bg-accent/60 focus-visible:bg-accent"
      >
        <Cover src={artwork.data?.thumb} pending={artwork.isPending} alt="" className="cover-small" />
        <span className="min-w-0 flex-1">
          <span className="block truncate type-body font-medium">{hit.title}</span>
          <span className="block truncate type-footnote text-muted-foreground" title={`Shared by ${album.username}`}>
            {where.filter(Boolean).join(", ")}
            {album.free_slot ? ", ready now" : album.queue_length ? `, ${album.queue_length} waiting` : ""}
            {speed ? `, ${speed}` : ""}
          </span>
        </span>
        <span className="shrink-0 text-right type-footnote">
          <span className={cn("block", TIER_TEXT[tier])}>{file.quality_label ?? "Unknown"}</span>
          <span className="block text-muted-foreground">{formatBytes(file.size)}</span>
        </span>
      </button>
    </li>
  )
})
