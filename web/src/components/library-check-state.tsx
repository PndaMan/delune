import { Link } from "@tanstack/react-router"
import type { ReactNode } from "react"

import { SectionError } from "@/components/empty-state"
import { Spinner } from "@/components/ui/spinner"
import type { CheckProgress } from "@/lib/api.generated"
import { albumParams, progressText } from "@/lib/library-checks"
import { cn } from "@/lib/utils"

/** A first check under way, and how far it has got. */
export function CheckingLine({ label, progress }: { label: string; progress?: CheckProgress | null }) {
  return (
    <p className="flex items-center gap-2 px-1 py-8 text-muted-foreground">
      <Spinner className="size-4" /> {label}
      {progress && progress.total > 0 && <span className="tabular-nums">{progressText(progress)}</span>}
    </p>
  )
}

/** What went wrong, with Try again. */
export function CheckFailed({ reason, onRetry }: { reason: string; onRetry: () => void }) {
  return <SectionError message={reason} retry={onRetry} />
}

/** The newest check failed; what's shown is from the one before. */
export function StaleCheck({ reason }: { reason: string | null }) {
  if (!reason) return null
  return <p className="border-b px-1 py-2 type-footnote text-destructive">{reason}</p>
}

/** An album's name in a row, opening its page. */
export function AlbumLink({
  artist,
  title,
  className,
  children,
}: {
  artist: string | null | undefined
  title: string
  className?: string
  children: ReactNode
}) {
  return (
    <Link
      to="/album/$artist/$title"
      params={albumParams(artist, title)}
      className={cn("outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring", className)}
    >
      {children}
    </Link>
  )
}
