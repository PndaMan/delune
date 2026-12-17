/** Limits per person, as People shows and steps them. Kept free of React for `bun test`. */
import type { Quota } from "@/lib/api"

export type QuotaKey = keyof Quota

/** Where a limit starts when someone turns "No limit" off. */
export const QUOTA_START: Record<QuotaKey, number> = { albums_per_day: 5, at_once: 2 }
const MAX = 999

/** The limit one step up or down. Never below 1; "No limit" is its own button. */
export function stepQuota(value: number | null, key: QuotaKey, delta: 1 | -1): number {
  if (value === null) return QUOTA_START[key]
  return Math.min(MAX, Math.max(1, value + delta))
}

/** "5 a day", "2 at once" or "No limit". */
export function quotaLabel(value: number | null, key: QuotaKey): string {
  if (value === null) return "No limit"
  return key === "albums_per_day" ? `${value} a day` : `${value} at once`
}
