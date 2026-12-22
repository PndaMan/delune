import { LoaderCircle, type LucideIcon } from "lucide-react"

import { cn } from "@/lib/utils"

/** For an icon that is already a variable (a play button's icon turning while it loads). */
export const SPIN = "animate-spin motion-reduce:animate-none"

/**
 * The only spinner, and only inside the control that's waiting: a button while its call runs, a
 * refresh icon while it refreshes, a row's status while it works. A screen or a section that's
 * loading shows skeletons (`@/components/ui/skeleton`) in its final layout instead.
 * See docs/ui-rounds/round-9/feedback.md; `web/test/feedback.test.ts` rejects bare `animate-spin`.
 *
 *     <Button disabled={save.isPending}>{save.isPending && <Spinner />} Save</Button>
 *     <Spinner icon={RefreshCw} spinning={refreshing} />
 */
export function Spinner({
  icon: Icon = LoaderCircle,
  spinning = true,
  className,
  ...props
}: {
  /** A refresh button keeps its own icon and turns it while it works. */
  icon?: LucideIcon
  spinning?: boolean
  className?: string
  "aria-label"?: string
}) {
  return (
    <Icon
      aria-hidden={props["aria-label"] ? undefined : true}
      {...props}
      className={cn(spinning && SPIN, className)}
    />
  )
}
