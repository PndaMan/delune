import { Link } from "@tanstack/react-router"
import type { ReactNode } from "react"

import { Cover, type CoverStatus } from "@/components/cover"
import { albumParams } from "@/lib/library-checks"
import { cn } from "@/lib/utils"

/**
 * The one album tile (round 11): square cover, the title, then one detail line (the artist, or
 * the year on an artist's own page). It opens the album's page (nav-map rule 3), so it's a real
 * link that preloads on hover. In the library or downloading shows on the cover, as on iOS.
 * An artist is the same tile with a round picture, opening their page.
 */
export function AlbumTile({
  artist,
  title,
  cover,
  detail,
  status,
  badge,
  className,
}: {
  artist: string | null | undefined
  title: string
  cover: string | null | undefined
  /** The line under the title; the artist when left out. */
  detail?: ReactNode
  status?: CoverStatus
  /** Drawn over the cover's corner (the catalogue mark). */
  badge?: ReactNode
  className?: string
}) {
  return (
    <Link
      to="/album/$artist/$title"
      params={albumParams(artist, title)}
      search={{}}
      className={cn("group block w-full rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring", className)}
    >
      <TileArt cover={cover} status={status} badge={badge} />
      <span className="mt-2 block truncate type-detail font-medium">{title}</span>
      <span className="block truncate type-footnote text-muted-foreground">{detail ?? artist}</span>
    </Link>
  )
}

export function ArtistTile({ name, picture, className }: { name: string; picture: string | null | undefined; className?: string }) {
  return (
    <Link
      to="/artist/$name"
      params={{ name }}
      className={cn("group block w-full rounded-xl text-center outline-none focus-visible:ring-2 focus-visible:ring-ring", className)}
    >
      <TileArt cover={picture} round />
      <span className="mt-2 block truncate type-detail font-medium">{name}</span>
    </Link>
  )
}

function TileArt({ cover, status, badge, round = false }: { cover: string | null | undefined; status?: CoverStatus; badge?: ReactNode; round?: boolean }) {
  return (
    <span className="relative block transition-transform group-hover:scale-[1.03]">
      <Cover
        src={cover ?? undefined}
        alt=""
        status={status}
        className={cn("aspect-square w-full shadow-md", round ? "rounded-full" : "rounded-xl")}
      />
      {badge}
    </span>
  )
}

/**
 * A horizontal shelf of tiles that bleeds to the screen's edges but starts on the page margin
 * (round 8). Tiles are 148 wide, as iOS `CoverSize.shelf`.
 */
export function TileRow({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <ul
      className={cn(
        "-mx-page flex snap-x scroll-px-page gap-4 overflow-x-auto px-page pb-2 [scrollbar-width:thin]",
        className,
      )}
    >
      {children}
    </ul>
  )
}

export function TileRowItem({ children }: { children: ReactNode }) {
  return <li className="w-37 shrink-0 snap-start">{children}</li>
}

/** A grid of tiles (an artist's albums, a whole shelf, new releases): two across on a phone, six on a desktop. */
export function TileGrid({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <ul className={cn("grid grid-cols-2 gap-x-4 gap-y-6 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6", className)}>
      {children}
    </ul>
  )
}
