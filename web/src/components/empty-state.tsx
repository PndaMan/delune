import { RotateCw } from "lucide-react"
import { useEffect, useRef } from "react"

import { Moon } from "@/components/moon"
import { Button } from "@/components/ui/button"
import { SkeletonLines, SkeletonRows, SkeletonTiles } from "@/components/ui/skeleton"
import { errorText, OFFLINE_LINE } from "@/lib/api"
import { asTitle } from "@/lib/format"
import { cn } from "@/lib/utils"

// The three screen states every page shares: nothing to show, waiting, and failed. Empty and
// failed are a moon, one short title and at most one action; waiting is skeletons in the page's
// own layout. No explanations: the title and the button say it.

type Props = {
  illumination: number
  title: string
  /** A fact the title can't hold (a count, a name). Never an explanation. */
  children?: React.ReactNode
  action?: React.ReactNode
  glow?: boolean
  className?: string
}

/** A quiet, centred message with a moon: used wherever there's nothing to show yet. */
export function EmptyState({ illumination, title, children, action, glow = true, className }: Props) {
  return (
    <div className={cn("mx-auto flex max-w-md flex-col items-center px-6 py-20 text-center", className)}>
      <Moon illumination={illumination} size={72} glow={glow} />
      <h2 className="type-title mt-7 text-balance">{title}</h2>
      {children && <div className="mt-3 type-body leading-relaxed text-pretty text-muted-foreground">{children}</div>}
      {action && <div className="mt-7">{action}</div>}
    </div>
  )
}

/**
 * Nothing in one section of a page that has others ("Nobody right now", "No artists"): one quiet
 * line where the rows would be, no moon, no full stop. A whole page with nothing uses EmptyState.
 */
export function EmptyLine({ children, className }: { children: React.ReactNode; className?: string }) {
  return <p className={cn("py-6 type-body text-muted-foreground", className)}>{children}</p>
}

/**
 * One section of a page failed (a settings panel, a list inside a page): the reason in red where
 * the rows would be, and Try again beside it. Flat, no box: the whole page failing uses ErrorState.
 */
export function SectionError({
  error,
  message,
  retry,
  busy = false,
  className,
}: {
  error?: unknown
  message?: string | null
  retry?: () => void
  busy?: boolean
  className?: string
}) {
  return (
    <div role="alert" className={cn("flex flex-wrap items-center gap-3 py-6", className)}>
      <p className="min-w-0 flex-1 type-body text-destructive">{message || errorText(error)}</p>
      {retry && (
        <Button variant="outline" size="sm" onClick={retry} disabled={busy}>
          <RotateCw /> Try again
        </Button>
      )}
    </div>
  )
}

/**
 * Something failed: a new moon, one human line for what, and Try again. When delune can't be
 * reached it also tries again by itself, every few seconds and the moment the network is back,
 * as Apple Music and Plexamp reconnect without being asked. `fix` is a second action that goes
 * to where the problem is put right (Connections, say), for people who may change it.
 */
export function ErrorState({
  error,
  message,
  retry,
  fix,
  className,
}: {
  error?: unknown
  /** A line that's already human, e.g. from a search stream. */
  message?: string | null
  retry?: () => void
  fix?: React.ReactNode
  className?: string
}) {
  const line = message || errorText(error)
  useReconnect(line === OFFLINE_LINE ? retry : undefined)
  return (
    <div role="alert">
      <EmptyState
        illumination={0}
        glow={false}
        title={asTitle(line)}
        className={className}
        action={
          (retry || fix) && (
            <div className="flex flex-wrap justify-center gap-inline">
              {fix}
              {retry && (
                <Button variant="outline" onClick={retry}>
                  <RotateCw /> Try again
                </Button>
              )}
            </div>
          )
        }
      />
    </div>
  )
}

/** While delune is unreachable: try again every few seconds, and as soon as the browser is back online. */
const RECONNECT_MS = 5000
function useReconnect(retry: (() => void) | undefined) {
  const latest = useRef(retry)
  useEffect(() => {
    latest.current = retry
  })
  const on = !!retry
  useEffect(() => {
    if (!on) return
    const again = () => latest.current?.()
    window.addEventListener("online", again)
    const timer = window.setInterval(again, RECONNECT_MS)
    return () => {
      window.removeEventListener("online", again)
      window.clearInterval(timer)
    }
  }, [on])
}

/**
 * Waiting on the server: placeholders in the shape of what's coming, never a spinner or a lone
 * moon (round 9). Rows by default; `tiles` for a grid of covers, `lines` for text.
 */
export function LoadingState({
  shape = "rows",
  count,
  className,
}: {
  shape?: "rows" | "tiles" | "lines"
  count?: number
  className?: string
}) {
  if (shape === "tiles") return <SkeletonTiles count={count} className={cn("mt-group", className)} />
  if (shape === "lines") return <SkeletonLines count={count} className={cn("mt-group", className)} />
  return <SkeletonRows count={count} className={cn("mt-2", className)} />
}
