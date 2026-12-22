import { cn } from "@/lib/utils"

/**
 * Placeholders in the final layout, shown the moment a screen opens instead of a spinner
 * (docs/ui-rounds/round-9/feedback.md). Each one has the shape of the real thing it stands in for,
 * so nothing jumps when the data lands: a list row, a cover tile, a sheet header, lines of text.
 * They pulse gently and hold still under Reduce Motion. Screen readers hear one "Loading".
 */
function Skeleton({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="skeleton"
      className={cn("animate-pulse rounded-md bg-muted/70 motion-reduce:animate-none", className)}
      {...props}
    />
  )
}

/** The wrapper every placeholder shares: one status for assistive tech, nothing to tab to. */
function Placeholder({ className, children, ...props }: React.ComponentProps<"div">) {
  return (
    <div role="status" aria-label="Loading" aria-busy className={className} {...props}>
      {children}
    </div>
  )
}

type RowArt = "cover" | "large" | "avatar" | "number" | "none"

const ART: Record<RowArt, string> = {
  cover: "size-10 rounded-lg",
  large: "size-14 rounded-xl",
  avatar: "size-10 rounded-full",
  number: "h-4 w-5 rounded",
  none: "hidden",
}

/**
 * List rows: art, a title and a detail line, the height of the real rows (56 with art, 44 without).
 * Later rows fade, so a short list doesn't read as six empty results.
 */
function SkeletonRows({
  count = 6,
  art = "cover",
  className,
}: {
  count?: number
  art?: RowArt
  className?: string
}) {
  return (
    <Placeholder className={cn("divide-y divide-border/40", className)}>
      {Array.from({ length: count }, (_, i) => (
        <div
          key={i}
          className={cn("flex items-center gap-inline py-row", art === "none" || art === "number" ? "min-h-11" : "min-h-14")}
          style={{ opacity: 1 - (i / count) * 0.7 }}
        >
          <Skeleton className={cn("shrink-0", ART[art])} />
          <div className="min-w-0 flex-1 space-y-2">
            <Skeleton className="h-4" style={{ width: `${40 + ((i * 23) % 35)}%` }} />
            {art !== "number" && art !== "none" && <Skeleton className="h-3 w-1/4 bg-muted/50" />}
          </div>
        </div>
      ))}
    </Placeholder>
  )
}

/** Cover tiles: square art with a title and a year under it, in the grid or shelf they'll fill. */
function SkeletonTiles({
  count = 4,
  className,
  round = false,
}: {
  count?: number
  /** Artist pictures are round. */
  round?: boolean
  className?: string
}) {
  return (
    <Placeholder className={cn("grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-4", className)}>
      {Array.from({ length: count }, (_, i) => (
        <div key={i}>
          <Skeleton className={cn("aspect-square w-full", round ? "rounded-full" : "rounded-2xl")} />
          <Skeleton className="mt-3 h-4 w-3/4" />
          <Skeleton className="mt-2 h-3 w-1/3 bg-muted/50" />
        </div>
      ))}
    </Placeholder>
  )
}

/** A sheet or page header: the cover, the title block and the one action, as Album and Release lay them out. */
function SkeletonHeader({ className, cover = "size-28" }: { className?: string; cover?: string }) {
  return (
    <Placeholder className={cn("flex items-center gap-6", className)}>
      <Skeleton className={cn("shrink-0 rounded-2xl", cover)} />
      <div className="min-w-0 flex-1">
        <Skeleton className="h-7 w-2/3" />
        <Skeleton className="mt-2 h-4 w-1/3 bg-muted/50" />
        <Skeleton className="mt-6 h-10 w-36 rounded-full" />
      </div>
    </Placeholder>
  )
}

/** Lines of text (lyrics, a report), ragged like real text. */
function SkeletonLines({ count = 6, className }: { count?: number; className?: string }) {
  return (
    <Placeholder className={cn("space-y-3", className)}>
      {Array.from({ length: count }, (_, i) => (
        <Skeleton key={i} className="h-4" style={{ width: `${55 + ((i * 37) % 40)}%` }} />
      ))}
    </Placeholder>
  )
}

export { Skeleton, SkeletonHeader, SkeletonLines, SkeletonRows, SkeletonTiles }
