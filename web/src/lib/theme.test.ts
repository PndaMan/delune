// Run with `bun test`. Not part of the app's typecheck (see tsconfig.app.json).
import { describe, expect, test } from "bun:test"
import { readFileSync } from "node:fs"

import { type Accent, parseStored, resolveTheme, type Theme } from "./theme"

const THEMES: Theme[] = ["system", "night", "blue-hour", "midnight", "forest"]

describe("resolveTheme", () => {
  test("System follows the device", () => {
    expect(resolveTheme("system", true).dark).toBe(false)
    expect(resolveTheme("system", false).dark).toBe(true)
  })

  test("Blue hour is the only light theme, whatever the device says", () => {
    for (const prefersLight of [true, false]) {
      expect(resolveTheme("blue-hour", prefersLight)).toEqual({ dark: false, midnight: false, forest: false })
      expect(resolveTheme("night", prefersLight)).toEqual({ dark: true, midnight: false, forest: false })
      expect(resolveTheme("midnight", prefersLight)).toEqual({ dark: true, midnight: true, forest: false })
      expect(resolveTheme("forest", prefersLight)).toEqual({ dark: true, midnight: false, forest: true })
    }
  })
})

describe("parseStored", () => {
  test("reads what applyAppearance saved", () => {
    expect(parseStored('{"theme":"forest","accent":"ember"}')).toEqual({ theme: "forest", accent: "ember" })
  })

  test("falls back to System and Moon for anything else", () => {
    for (const raw of [null, "", "not json", "null", "[]", '{"theme":"sepia","accent":"neon"}']) {
      expect(parseStored(raw)).toEqual({ theme: "system", accent: "moon" })
    }
    expect(parseStored('{"theme":"midnight"}')).toEqual({ theme: "midnight", accent: "moon" })
  })
})

/** Runs index.html's inline boot script against a fake page and reports what it painted. */
function boot(saved: string | null, prefersLight: boolean) {
  const html = readFileSync(new URL("../../index.html", import.meta.url), "utf8")
  const script = /<script id="theme-boot">([\s\S]*?)<\/script>/.exec(html)?.[1]
  if (!script) throw new Error("index.html has no theme-boot script")
  const classes = new Set<string>()
  const root = {
    dataset: {} as Record<string, string>,
    classList: { toggle: (name: string, on: boolean) => void (on ? classes.add(name) : classes.delete(name)) },
  }
  const metas = [{ content: "", setAttribute: (_: string, value: string) => void (metas[0].content = value) }]
  const page = {
    localStorage: { getItem: () => saved },
    matchMedia: () => ({ matches: prefersLight }),
    document: { documentElement: root, querySelectorAll: () => metas },
  }
  new Function("localStorage", "matchMedia", "document", script)(page.localStorage, page.matchMedia, page.document)
  return { classes, accent: root.dataset.accent, themeColor: metas[0].content }
}

describe("index.html paints the saved theme before the app loads", () => {
  test("it agrees with resolveTheme for every theme, device setting and accent", () => {
    const accents: Accent[] = ["moon", "aurora", "dusk", "ember", "tide", "fern"]
    for (const theme of THEMES) {
      for (const prefersLight of [true, false]) {
        for (const accent of accents) {
          const painted = boot(JSON.stringify({ theme, accent }), prefersLight)
          const want = resolveTheme(theme, prefersLight)
          expect({
            dark: painted.classes.has("dark"),
            midnight: painted.classes.has("midnight"),
            forest: painted.classes.has("forest"),
          }).toEqual(want)
          expect(painted.accent).toBe(accent === "moon" ? undefined : accent)
          expect(painted.themeColor).toBe(want.dark ? (want.midnight ? "#000000" : want.forest ? "#0b1712" : "#0f1226") : "#e9ebf4")
        }
      }
    }
  })

  test("nothing saved, or junk saved, follows the device", () => {
    expect(boot(null, true).classes.has("dark")).toBe(false)
    expect(boot("not json", false).classes.has("dark")).toBe(true)
    expect(boot('{"theme":"sepia"}', true).classes.has("dark")).toBe(false)
  })
})
