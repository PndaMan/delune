import { ChevronLeft } from "lucide-react"

import { useBack } from "@/lib/back"
import { cn } from "@/lib/utils"

/**
 * A pushed page's back button, at its top left: it names the page you came from
 * and takes you back to it as you left it. Opened from a link, it names `parent`.
 */
export function BackLink({
  parent,
  className,
}: {
  parent: { to: string; label: string; search?: Record<string, unknown> }
  className?: string
}) {
  const back = useBack(parent)
  return (
    <button
      type="button"
      onClick={back.go}
      className={cn(
        "-ml-2 inline-flex max-w-full min-h-11 items-center gap-0.5 rounded-lg pr-2 type-body text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring",
        className,
      )}
    >
      <ChevronLeft className="size-5 shrink-0" />
      <span className="truncate">{back.label}</span>
    </button>
  )
}
