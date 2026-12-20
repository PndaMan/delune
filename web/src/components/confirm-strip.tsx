import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

/**
 * The one confirmation deletes get, and only when they can't be undone (files leave the disk, a
 * copy downloading is thrown away). Clearing an item from a list never asks.
 */
export function ConfirmStrip({
  question,
  action = "Delete",
  cancel = "Keep it",
  onConfirm,
  onCancel,
  className,
  children,
}: {
  question: string
  action?: string
  cancel?: string
  onConfirm: () => void
  onCancel: () => void
  className?: string
  /** An option that goes with the answer, e.g. a checkbox. */
  children?: React.ReactNode
}) {
  return (
    <div
      role="alertdialog"
      aria-label={question}
      className={cn("flex flex-wrap items-center gap-3 bg-destructive/8 px-4 py-3 sm:px-5", className)}
    >
      <p className="min-w-0 flex-1 type-detail">{question}</p>
      {children}
      <Button variant="ghost" size="sm" onClick={onCancel}>
        {cancel}
      </Button>
      <Button variant="destructive" size="sm" onClick={onConfirm} autoFocus>
        {action}
      </Button>
    </div>
  )
}
