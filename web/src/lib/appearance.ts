import { useMutation, useQueryClient } from "@tanstack/react-query"

import { type Me, toApiError } from "@/lib/api"
import {
  type Accent,
  type Appearance,
  DEFAULT_APPEARANCE,
  parseStored,
  resolveTheme,
  STORAGE_KEY,
  type Theme,
} from "@/lib/theme"

export type { Accent, Appearance, Theme }
export type SourceChoice = { source: import("@/lib/api").Provider; enabled: boolean }
export type Preferences = {
  auto_playlists: boolean
  quality: import("@/lib/wishlist").MinQuality
  sources: SourceChoice[]
  share_listening: boolean
}

export const THEMES: { id: Theme; label: string; swatch: [string, string] }[] = [
  { id: "system", label: "System", swatch: ["#0f1226", "#e9ebf4"] },
  { id: "night", label: "Night", swatch: ["#0f1226", "#161a33"] },
  { id: "blue-hour", label: "Blue hour", swatch: ["#e9ebf4", "#f5f6fa"] },
  { id: "midnight", label: "Midnight", swatch: ["#000000", "#0b0c16"] },
  { id: "forest", label: "Forest", swatch: ["#0b1712", "#11211a"] },
]

export const ACCENTS: { id: Accent; label: string; color: string }[] = [
  { id: "moon", label: "Moon", color: "#ab9dff" },
  { id: "aurora", label: "Aurora", color: "#6fe0d6" },
  { id: "dusk", label: "Dusk", color: "#ff9ec7" },
  { id: "ember", label: "Ember", color: "#ffbe73" },
  { id: "tide", label: "Tide", color: "#8cbcff" },
  { id: "fern", label: "Fern", color: "#9ee29a" },
]

const prefersLight = window.matchMedia("(prefers-color-scheme: light)")

function stored(): Appearance {
  try {
    return parseStored(localStorage.getItem(STORAGE_KEY))
  } catch {
    return DEFAULT_APPEARANCE
  }
}

let current = stored()

/** The look on screen now (the account's, once the session has loaded). */
export const currentAppearance = () => current

/** Paint the page for an appearance, and remember it so the next load starts right. */
export function applyAppearance(appearance: Appearance = current) {
  current = appearance
  const root = document.documentElement
  const { dark, midnight, forest } = resolveTheme(appearance.theme, prefersLight.matches)
  root.classList.toggle("dark", dark)
  root.classList.toggle("midnight", midnight)
  root.classList.toggle("forest", forest)
  root.dataset.accent = appearance.accent
  const background = getComputedStyle(root).getPropertyValue("--background").trim()
  if (background) {
    document.querySelectorAll('meta[name="theme-color"]').forEach((meta) => meta.setAttribute("content", background))
  }
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(appearance))
  } catch {
    // Storage unavailable: the account still has it.
  }
}

// System follows the device live, including when it switches at sunset.
prefersLight.addEventListener("change", () => applyAppearance())

/** Changes the look at once, saves it to the account, and puts it back if that fails. */
export function useSetAppearance() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: async (appearance: Appearance) => {
      const res = await fetch("/api/v1/session/appearance", {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(appearance),
      })
      if (!res.ok) throw await toApiError(res)
      return appearance
    },
    onMutate: async (appearance) => {
      // A session refetch already on its way would answer with the old look.
      await client.cancelQueries({ queryKey: ["session"] })
      const previous = currentAppearance()
      applyAppearance(appearance)
      client.setQueryData<Me | null>(["session"], (me) => (me ? { ...me, appearance } : me))
      return { previous }
    },
    onError: (_error, _appearance, context) => {
      if (!context) return
      applyAppearance(context.previous)
      client.setQueryData<Me | null>(["session"], (me) => (me ? { ...me, appearance: context.previous } : me))
    },
  })
}

export function useSetPreferences() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: async (preferences: Preferences) => {
      const res = await fetch("/api/v1/session/preferences", {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(preferences),
      })
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as Preferences
    },
    onMutate: (preferences) =>
      client.setQueryData<Me | null>(["session"], (me) => (me ? { ...me, preferences } : me)),
    onError: () => void client.invalidateQueries({ queryKey: ["session"] }),
  })
}

/** Profile pictures are stored this size, cropped square from the middle. */
const AVATAR_SIZE = 512

/**
 * Any picture, any size, as a square JPEG small enough to upload. Phone photos are
 * often several megabytes, and their orientation is applied here too.
 */
export async function fitAvatar(file: File): Promise<Blob> {
  const url = URL.createObjectURL(file)
  try {
    // An <img> decodes whatever the browser can show (HEIC on Safari too) and
    // applies the photo's orientation when drawn.
    const image = new Image()
    image.src = url
    try {
      await image.decode()
    } catch {
      throw new Error("That picture couldn't be read. Try a JPEG or PNG.")
    }
    const width = image.naturalWidth
    const height = image.naturalHeight
    const side = Math.min(width, height)
    const size = Math.min(AVATAR_SIZE, side)
    const canvas = document.createElement("canvas")
    canvas.width = canvas.height = size
    const ctx = canvas.getContext("2d")
    if (!ctx) throw new Error("This browser can't prepare pictures.")
    ctx.imageSmoothingQuality = "high"
    ctx.drawImage(image, (width - side) / 2, (height - side) / 2, side, side, 0, 0, size, size)
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.88))
    if (!blob) throw new Error("That picture couldn't be prepared.")
    return blob
  } finally {
    URL.revokeObjectURL(url)
  }
}

export function useSetAvatar() {
  const client = useQueryClient()
  return useMutation({
    meta: { quiet: true },
    mutationFn: async (file: File | null) => {
      const body = file ? await fitAvatar(file) : undefined
      const res = await fetch("/api/v1/session/avatar", {
        method: file ? "PUT" : "DELETE",
        headers: body ? { "content-type": "image/jpeg" } : undefined,
        body,
      })
      if (!res.ok) throw await toApiError(res)
      return file ? ((await res.json()) as { avatar: number }).avatar : null
    },
    onSuccess: (avatar) => client.setQueryData<Me | null>(["session"], (me) => (me ? { ...me, avatar } : me)),
  })
}

export const avatarUrl = (username: string, version: number | null | undefined) =>
  version ? `/api/v1/avatars/${encodeURIComponent(username)}?v=${version}` : null
