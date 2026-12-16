/*
 * Which classes paint a theme. Pure, so it can be tested; index.html's inline script does the
 * same before the first paint (keep the two in step: theme.test.ts runs that script against this).
 */

export type Theme = "system" | "night" | "blue-hour" | "midnight" | "forest"
export type Accent = "moon" | "aurora" | "dusk" | "ember" | "tide" | "fern"
export type Appearance = { theme: Theme; accent: Accent }

export const STORAGE_KEY = "delune.appearance"
export const DEFAULT_APPEARANCE: Appearance = { theme: "system", accent: "moon" }

const THEME_IDS: readonly Theme[] = ["system", "night", "blue-hour", "midnight", "forest"]
const ACCENT_IDS: readonly Accent[] = ["moon", "aurora", "dusk", "ember", "tide", "fern"]

/** What this browser last used, or the default when there's nothing (or nothing sensible) saved. */
export function parseStored(raw: string | null): Appearance {
  try {
    const value = JSON.parse(raw ?? "null") as Partial<Appearance> | null
    return {
      theme: THEME_IDS.includes(value?.theme as Theme) ? (value!.theme as Theme) : DEFAULT_APPEARANCE.theme,
      accent: ACCENT_IDS.includes(value?.accent as Accent) ? (value!.accent as Accent) : DEFAULT_APPEARANCE.accent,
    }
  } catch {
    return DEFAULT_APPEARANCE
  }
}

/** Blue hour is the light theme; System picks it or Night from the device. */
export function resolveTheme(theme: Theme, prefersLight: boolean) {
  const dark = theme === "system" ? !prefersLight : theme !== "blue-hour"
  return { dark, midnight: dark && theme === "midnight", forest: dark && theme === "forest" }
}
