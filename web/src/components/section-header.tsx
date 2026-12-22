import { Link } from "@tanstack/react-router"
import { ChevronRight } from "lucide-react"
import type { ReactNode } from "react"

import { cn } from "@/lib/utils"

/**
 * The one section title (round 11): `type-section`, 12 above its content. With `to`, the whole
 * title is the link, with a chevron after it, instead of a separate "All →" text link. `detail`
 * is a fact beside it (a count, a total); `action` sits at the end of the line.
 */
export function SectionHeader({
  title,
  to,
  search,
  detail,
  action,
  className,
}: {
  title: ReactNode
  to?: string
  search?: Record<string, string>
  detail?: ReactNode
  action?: ReactNode
  className?: string
}) {
  const heading = <h2 className="type-section">{title}</h2>
  const facts = detail !== undefined && detail !== null && detail !== false && (
    <span className="type-footnote text-muted-foreground tabular-nums">{detail}</span>
  )
  if (!to && !facts && !action) return <div className={cn("mb-3", className)}>{heading}</div>
  return (
    <div className={cn("mb-3 flex items-center gap-3", action && "min-h-9", className)}>
      {to ? (
        <Link
          to={to}
          search={search as never}
          className="group flex w-fit items-center gap-1 rounded-md outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {heading}
          <ChevronRight className="size-5 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
        </Link>
      ) : (
        heading
      )}
      {facts}
      {action && <div className="ml-auto">{action}</div>}
    </div>
  )
}
