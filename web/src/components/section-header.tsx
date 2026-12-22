import { Link } from "@tanstack/react-router"
import { ChevronRight } from "lucide-react"

import { cn } from "@/lib/utils"

/**
 * A section title. With `to`, the whole title is the link, with a chevron after it,
 * instead of a separate "All →" text link.
 */
export function SectionHeader({
  title,
  to,
  search,
  className,
}: {
  title: string
  to?: string
  search?: Record<string, string>
  className?: string
}) {
  const heading = <h2 className="type-section">{title}</h2>
  if (!to) return <div className={cn("mb-3", className)}>{heading}</div>
  return (
    <Link
      to={to}
      search={search as never}
      className={cn(
        "group mb-3 flex w-fit items-center gap-1 rounded-md outline-none focus-visible:ring-2 focus-visible:ring-ring",
        className,
      )}
    >
      {heading}
      <ChevronRight className="size-5 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
    </Link>
  )
}
