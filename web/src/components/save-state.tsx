import { Check } from "lucide-react"
import { useEffect, useState } from "react"

import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { cn } from "@/lib/utils"

/**
 * How a setting that saves as it changes reports back (`useAutosave` in `@/lib/autosave`):
 * nothing while it works, a tick beside a field for a moment once it lands, and a line with the
 * reason and Try again when it doesn't.
 */

/** The reason a change didn't stick, and one way to send it again. */
export function SaveError({
  error,
  retry,
  className,
}: {
  error: string | null
  retry?: () => void
  className?: string
}) {
  if (!error) return null
  return (
    <p role="alert" className={cn("flex flex-wrap items-baseline gap-x-3 type-footnote text-destructive", className)}>
      <span className="min-w-0">{error}</span>
      {retry && (
        <button
          type="button"
          onClick={retry}
          className="min-h-hit font-medium text-foreground underline-offset-4 hover:underline focus-visible:underline focus-visible:outline-none sm:min-h-0"
        >
          Try again
        </button>
      )}
    </p>
  )
}

/** How long a field's tick stays after it saved. */
export const TICK_MS = 1400

/**
 * A field's quiet "it saved": a small tick that shows for a moment after `at` and fades (150 ms).
 * While the save runs it's the shared spinner, the size of the tick, so nothing moves.
 */
export function SavedTick({ at, pending, className }: { at: number; pending?: boolean; className?: string }) {
  // The last save whose tick has gone; a newer one shows.
  const [faded, setFaded] = useState(0)
  const shown = at > faded
  useEffect(() => {
    if (!at) return
    const timer = window.setTimeout(() => setFaded(at), TICK_MS)
    return () => window.clearTimeout(timer)
  }, [at])
  if (pending) return <Spinner className={cn("size-4 shrink-0 text-muted-foreground", className)} aria-label="Saving" />
  return (
    <Check
      aria-hidden={!shown}
      aria-label={shown ? "Saved" : undefined}
      className={cn(
        "size-4 shrink-0 text-q-lossless transition-opacity duration-150 motion-reduce:transition-none",
        shown ? "opacity-100" : "opacity-0",
        className,
      )}
    />
  )
}

/**
 * A text field that saves when you leave it or press Enter, not on every key (Apple Settings).
 * Escape puts the saved value back. It follows the saved value, so a refused change snaps back.
 */
export function CommitField({
  value,
  onCommit,
  className,
  tick,
  wrapClassName,
  ...props
}: {
  value: string
  onCommit: (value: string) => void
  /** A `SavedTick`, shown inside the field's trailing edge. */
  tick?: React.ReactNode
  /** Classes for the box around the field and its tick (margins, flex). */
  wrapClassName?: string
} & Omit<React.ComponentProps<"input">, "value" | "onChange">) {
  const [text, setText] = useState(value)
  const [saved, setSaved] = useState(value)
  if (saved !== value) {
    setSaved(value)
    setText(value)
  }
  const field = (
    <Input
      {...props}
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={(e) => {
        if (text.trim() !== value.trim()) onCommit(text.trim())
        props.onBlur?.(e)
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur()
        if (e.key === "Escape") setText(value)
        props.onKeyDown?.(e)
      }}
      className={cn(className, tick ? "w-full pr-9" : undefined)}
    />
  )
  if (!tick) return field
  return (
    <span className={cn("relative flex min-w-0 items-center", wrapClassName)}>
      {field}
      <span className="pointer-events-none absolute right-3 flex">{tick}</span>
    </span>
  )
}
