import { Star } from "lucide-react"

import { cn } from "@/lib/utils"

/**
 * Five stars, `value` of them filled. Faded when it's only a suggestion. With
 * `onRate`, each star is a button that sets that many.
 */
export function Stars({
  value,
  faded = false,
  onRate,
  size = 14,
  label,
  className,
}: {
  value: number
  faded?: boolean
  onRate?: (rating: number) => void
  size?: number
  /** What's being rated, for screen readers. */
  label?: string
  className?: string
}) {
  const stars = [1, 2, 3, 4, 5].map((n) => {
    const icon = (
      <Star
        style={{ width: size, height: size }}
        strokeWidth={1.8}
        className={cn(n > value ? "text-tertiary-foreground" : faded ? "fill-current text-tertiary-foreground" : "fill-current text-star")}
      />
    )
    if (!onRate) return <span key={n}>{icon}</span>
    return (
      <button
        key={n}
        type="button"
        onClick={() => onRate(n)}
        aria-label={`${n} ${n === 1 ? "star" : "stars"}${label ? ` for ${label}` : ""}`}
        aria-pressed={!faded && n === value}
        className="rounded-sm p-0.5 outline-none transition-transform hover:scale-110 focus-visible:ring-2 focus-visible:ring-ring"
      >
        {icon}
      </button>
    )
  })
  return (
    <span
      role={onRate ? "group" : "img"}
      aria-label={onRate ? label : `${value} of 5 stars${faded ? ", suggested" : ""}`}
      className={cn("inline-flex items-center", onRate ? "gap-0" : "gap-0.5", className)}
    >
      {stars}
    </span>
  )
}
