import { describe, expect, test } from "bun:test"
import { readdirSync, readFileSync, statSync } from "node:fs"
import { join, relative } from "node:path"

/**
 * Colour comes from the tokens (docs/ui-rounds/round-7/colour-tokens.md): web uses the theme colours in
 * index.css, iOS the `Palette` in UI/Theme. Text is a solid ink, never an opacity of one
 * (`text-muted-foreground/60`, `.ink.opacity(0.85)`), and components carry no raw colours (`#1da0c3`,
 * `text-yellow-400`, `Color(red:)`, `.orange`).
 *
 * A line may opt out with a `colour: <reason>` comment when the colour is data (a theme swatch) or not
 * text (a skeleton). BASELINE lists files other open PRs were editing when the tokens landed; counts may
 * only go down, and a file at zero loses its line.
 */
const BASELINE: Record<string, number> = {
}

const repo = join(import.meta.dir, "../..")

function files(dir: string, ext: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) return files(path, ext)
    return path.endsWith(ext) ? [path] : []
  })
}

const PALETTE = "red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose|slate|gray|zinc|neutral|stone"
const WEB = [
  /** An opacity on a text colour: `text-muted-foreground/70`, `placeholder:text-foreground/50`. */
  /(?<![\w-])text-[a-z][\w-]*\/\d+/g,
  /** Raw colours in a component: hex, rgb()/hsl(), or Tailwind's own palette. */
  /(?<![\w&])#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3})(?![\w-])/g,
  /\b(?:rgba?|hsla?|oklch)\(/g,
  new RegExp(`(?<![\\w-])(?:text|bg|border|fill|stroke|ring|outline|decoration|from|via|to)-(?:${PALETTE})-\\d{2,3}\\b`, "g"),
]
const IOS = [
  /** An opacity on a colour used for text or glyphs. */
  /foregroundStyle\(.*\.opacity\(/g,
  /** Raw colours outside UI/Theme. */
  /\b(?:UI)?Color\((?:hex|red|white|hue):/g,
  /(?<![\w.])\.(?:red|orange|yellow|green|mint|teal|cyan|blue|indigo|purple|pink|brown|gray)\b(?!\s*[:=(])/g,
]

const optedOut = (line: string) => /\/\/ colour: \w/.test(line) || /\{\/\* colour: \w/.test(line)

function misses(): Record<string, number> {
  const found: Record<string, number> = {}
  const count = (path: string, patterns: RegExp[]) => {
    const lines = readFileSync(path, "utf8").split("\n").filter((line) => !optedOut(line))
    const n = lines.reduce((sum, line) => sum + patterns.reduce((s, p) => s + (line.match(p)?.length ?? 0), 0), 0)
    if (n > 0) found[relative(repo, path)] = n
  }
  for (const path of files(join(repo, "web/src"), ".tsx")) count(path, WEB)
  for (const dir of ["ios/Delune/Screens", "ios/Delune/UI"]) {
    for (const path of files(join(repo, dir), ".swift")) {
      if (path.includes("/UI/Theme/") || path.includes("/Screens/Gallery/")) continue
      count(path, IOS)
    }
  }
  return found
}

/** The custom properties set in one `selector { … }` block of index.css. */
function block(css: string, selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`)
  if (start < 0) throw new Error(`no ${selector} block in index.css`)
  const body = css.slice(start, css.indexOf("}", start))
  return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]))
}

/** WCAG 2 contrast ratio of two `#rrggbb` colours. */
function contrast(a: string, b: string) {
  const lum = (hex: string) => {
    const n = parseInt(hex.slice(1), 16)
    const [r, g, bl] = [16, 8, 0].map((s) => {
      const c = ((n >> s) & 255) / 255
      return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
    })
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl
  }
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p)
  return (x + 0.05) / (y + 0.05)
}

const TEXT = ["foreground", "muted-foreground", "tertiary-foreground", "destructive", "warning", "q-hires", "q-lossless", "q-lossy", "q-unknown"]
const SURFACES = ["background", "card", "popover", "muted", "secondary"]

function themes() {
  const css = readFileSync(join(repo, "web/src/index.css"), "utf8")
  const light = block(css, ":root")
  const dark = { ...light, ...block(css, ".dark") }
  return { "blue hour": light, night: dark, midnight: { ...dark, ...block(css, ".dark.midnight") }, forest: { ...dark, ...block(css, ".dark.forest") } }
}

describe("colour tokens", () => {
  test("every text and state colour is solid and 4.5:1 on every surface, light and dark", () => {
    const low: string[] = []
    for (const [theme, tokens] of Object.entries(themes())) {
      for (const ink of TEXT) {
        if (!/^#[0-9a-f]{6}$/i.test(tokens[ink])) low.push(`${theme} ${ink} is ${tokens[ink]}, not a solid #rrggbb`)
        for (const under of SURFACES) {
          const ratio = contrast(tokens[ink], tokens[under])
          if (ratio < 4.5) low.push(`${theme} ${ink} on ${under}: ${ratio.toFixed(2)}`)
        }
      }
      const ratio = contrast(tokens["primary-foreground"], tokens.primary)
      if (ratio < 4.5) low.push(`${theme} primary-foreground on primary: ${ratio.toFixed(2)}`)
    }
    expect(low).toEqual([])
  })

  test("a field's edge is solid and 3:1 on every surface, light and dark (WCAG 1.4.11)", () => {
    const low: string[] = []
    for (const [theme, tokens] of Object.entries(themes())) {
      if (!/^#[0-9a-f]{6}$/i.test(tokens.input)) low.push(`${theme} input is ${tokens.input}, not a solid #rrggbb`)
      for (const under of SURFACES) {
        const ratio = contrast(tokens.input, tokens[under])
        if (ratio < 3) low.push(`${theme} input on ${under}: ${ratio.toFixed(2)}`)
      }
    }
    expect(low).toEqual([])
  })

  test("no opacity text or raw colours on web or iOS", () => {
    const over = Object.entries(misses())
      .filter(([path, n]) => n > (BASELINE[path] ?? 0))
      .map(([path, n]) => `${path}: ${n} (allowed ${BASELINE[path] ?? 0}); use a solid ink or a colour token`)
    expect(over).toEqual([])
  })

  test("the baseline only shrinks", () => {
    const now = misses()
    const stale = Object.entries(BASELINE)
      .filter(([path, n]) => (now[path] ?? 0) < n)
      .map(([path, n]) => `${path}: now ${now[path] ?? 0}, baseline ${n}; lower it`)
    expect(stale).toEqual([])
  })
})
