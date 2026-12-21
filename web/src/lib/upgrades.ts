import type { UpgradeAlbum } from "@/lib/api.generated"

export type UpgradeTier = "hires" | "lossless"

const TARGET_LABEL = { any: "FLAC", lossless: "FLAC", "hi-res": "Hi-res FLAC" } as const

/** `FLAC 24/96` is hi-res: deeper than 16 bits or faster than 48 kHz. `FLAC 16/44.1` and plain `FLAC` aren't. */
export function qualityTier(label: string): UpgradeTier {
  const match = /(\d+)\s*\/\s*(\d+(?:\.\d+)?)/.exec(label)
  if (!match) return "lossless"
  return Number(match[1]) > 16 || Number(match[2]) > 48 ? "hires" : "lossless"
}

/**
 * Where an upgrade row's arrow points: the copy found ahead (`FLAC 24/96`), which Get fetches,
 * or else what Upgrade will hunt for.
 */
export function upgradeTo(album: Pick<UpgradeAlbum, "target" | "better">): {
  label: string
  tier: UpgradeTier
  found: boolean
} {
  const better = album.better?.trim()
  if (better) return { label: better, tier: qualityTier(better), found: true }
  return { label: TARGET_LABEL[album.target], tier: album.target === "hi-res" ? "hires" : "lossless", found: false }
}
