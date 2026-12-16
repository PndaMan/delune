import { RotateCw } from "lucide-react"

import { Moon } from "@/components/moon"
import { Button } from "@/components/ui/button"
import { errorText } from "@/lib/api"
import { cn } from "@/lib/utils"

// The three screen states every page shares: nothing to show, waiting, and failed. A moon, one
// short title, at most one action. No explanations: the title and the button say it.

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
      <h2 className="type-title mt-7 text-[26px] text-balance">{title}</h2>
      {children && <div className="mt-3 text-[15px] leading-relaxed text-pretty text-muted-foreground">{children}</div>}
      {action && <div className="mt-7">{action}</div>}
    </div>
  )
}

/** Something failed: a new moon, one human line for what, and Try again. */
export function ErrorState({
  error,
  message,
  retry,
  className,
}: {
  error?: unknown
  /** A line that's already human, e.g. from a search stream. */
  message?: string | null
  retry?: () => void
  className?: string
}) {
  return (
    <div role="alert">
      <EmptyState
        illumination={0}
        glow={false}
        title={message || errorText(error)}
        className={className}
        action={
          retry && (
            <Button variant="outline" onClick={retry}>
              <RotateCw /> Try again
            </Button>
          )
        }
      />
    </div>
  )
}

/** Waiting on the server: the moon slowly waxes and wanes. No spinner, no words. */
export function LoadingState({ className }: { className?: string }) {
  return (
    <div role="status" aria-label="Loading" className={cn("flex justify-center py-20", className)}>
      <div className="animate-pulse motion-reduce:animate-none">
        <Moon illumination={0.5} size={56} glow />
      </div>
    </div>
  )
}
