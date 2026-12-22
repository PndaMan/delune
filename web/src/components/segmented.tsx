import type { ReactNode } from "react"

import { cn } from "@/lib/utils"

/**
 * The one segmented control (round 11), as iOS's `.pickerStyle(.segmented)` everywhere: a quiet track
 * with the chosen segment raised. Search's kinds, History's filter, Uploads' period and Soulseek's
 * sections all use it, so "pick one of these" looks the same on every screen. A segment may carry a
 * count after its label.
 */
export function Segmented<T extends string>({
  value,
  onChange,
  options,
  label,
  className,
}: {
  value: T
  onChange: (value: T) => void
  options: readonly { value: T; label: ReactNode; count?: ReactNode }[]
  /** For screen readers: what the choice is about. */
  label: string
  className?: string
}) {
  return (
    <div role="radiogroup" aria-label={label} className={cn(TRACK, className)}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={value === option.value}
          onClick={() => onChange(option.value)}
          className={segment(value === option.value)}
        >
          {option.label}
          {option.count !== undefined && option.count !== null && <SegmentCount active={value === option.value}>{option.count}</SegmentCount>}
        </button>
      ))}
    </div>
  )
}

/** The track and a segment's look, for segments that are links (Soulseek's sections). */
export const TRACK = "flex w-fit max-w-full gap-0.5 overflow-x-auto rounded-full bg-muted p-0.5 [scrollbar-width:none]"

/** `fill`: the segments share a phone's full width (four sections with counts), as iOS does. */
export function segment(active: boolean, fill = false) {
  return cn(
    "flex h-9 shrink-0 items-center justify-center gap-2 rounded-full px-4 type-detail font-medium whitespace-nowrap transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
    fill && "min-w-0 flex-1 gap-1 px-1 sm:flex-none sm:gap-2 sm:px-4",
    active ? "bg-background text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground",
  )
}

export function SegmentCount({ active, children }: { active: boolean; children: ReactNode }) {
  return <span className={cn("font-normal tabular-nums", active ? "text-muted-foreground" : "text-tertiary-foreground")}>{children}</span>
}
