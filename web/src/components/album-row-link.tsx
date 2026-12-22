import { Link } from "@tanstack/react-router"
import type { ReactNode } from "react"

import { albumParams } from "@/lib/library-checks"
import { cn } from "@/lib/utils"

/**
 * A row's cover and title, opening the album's page: in the library, or as a release to get
 * (nav-map rule 3). A real link, so it preloads on hover and opens in a new tab; the row's own
 * buttons and menus sit beside it.
 */
export function AlbumRowLink({
  artist,
  title,
  label,
  className,
  children,
}: {
  artist: string | null | undefined
  title: string
  /** For screen readers, when the row's words aren't the album's name. */
  label?: string
  className?: string
  children: ReactNode
}) {
  return (
    <Link
      to="/album/$artist/$title"
      params={albumParams(artist, title)}
      search={{}}
      aria-label={label}
      className={cn(
        "flex min-w-0 flex-1 items-center gap-inline rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring",
        className,
      )}
    >
      {children}
    </Link>
  )
}
