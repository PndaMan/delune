import type { QueryKey } from "@tanstack/react-query"
import { LoaderCircle, RotateCw, X } from "lucide-react"

import { Button } from "@/components/ui/button"
import { useStarts } from "@/lib/optimistic"
import { cn } from "@/lib/utils"

/** Something just tapped, on its way: a small spinner, and a word or two if the spot needs one. */
export function Starting({ children, className }: { children?: React.ReactNode; className?: string }) {
  return (
    <span
      role="status"
      aria-label={children ? undefined : "Starting"}
      className={cn("inline-flex items-center gap-1.5 text-[13.5px] text-muted-foreground", className)}
    >
      <LoaderCircle className="size-3.5 animate-spin motion-reduce:animate-none" />
      {children}
    </span>
  )
}

/** A covered row while it starts: the row itself, softly pulsing until the server's row replaces it. */
export function StartingRow({
  starting,
  children,
  className,
}: {
  starting: boolean
  children: React.ReactNode
  className?: string
}) {
  return (
    <div aria-busy={starting} className={cn(starting && "animate-pulse motion-reduce:animate-none", className)}>
      {children}
    </div>
  )
}

/** Why something didn't start, on one line, with a way to try again or let it go. */
export function FailedLine({
  reason,
  what,
  onRetry,
  onDismiss,
  className,
}: {
  reason: string
  /** What it was, when the line isn't next to it already. */
  what?: string | null
  onRetry?: () => void
  onDismiss?: () => void
  className?: string
}) {
  return (
    <div role="alert" className={cn("flex min-w-0 items-center gap-1 text-[13.5px]", className)}>
      <p className="min-w-0 flex-1 truncate text-destructive">
        {what && <span className="font-medium">{what}: </span>}
        {reason}
      </p>
      {onRetry && (
        <Button variant="ghost" size="sm" onClick={onRetry}>
          <RotateCw /> Try again
        </Button>
      )}
      {onDismiss && (
        <Button variant="ghost" size="icon-sm" aria-label="Dismiss" onClick={onDismiss}>
          <X />
        </Button>
      )}
    </div>
  )
}

/** Everything on a list that didn't start, each with why. Nothing when all went through. */
export function FailedStarts({ queryKey, className }: { queryKey: QueryKey; className?: string }) {
  const { failed, dismiss } = useStarts(queryKey)
  if (!failed.length) return null
  return (
    <ul className={cn("space-y-1", className)}>
      {failed.map((s) => (
        <li key={s.id}>
          <FailedLine what={s.label} reason={s.reason ?? "Didn't start."} onDismiss={() => dismiss(s.id)} />
        </li>
      ))}
    </ul>
  )
}
