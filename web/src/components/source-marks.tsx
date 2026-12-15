import { cn } from "@/lib/utils"

/**
 * Marks a cover as an album from the Deezer catalogue: something that exists, not a copy
 * anyone is sharing. Sits in the cover's corner.
 */
export function CatalogueMark({ className }: { className?: string }) {
  return (
    <span
      role="img"
      aria-label="From Deezer"
      title="From Deezer"
      className={cn(
        "absolute right-1.5 bottom-1.5 flex size-6 items-end justify-center gap-[2px] rounded-full bg-black/65 pb-[7px] backdrop-blur-sm",
        className,
      )}
    >
      {[5, 9, 7, 11].map((h, i) => (
        <span key={i} className="w-[2px] rounded-full bg-white/90" style={{ height: h }} />
      ))}
    </span>
  )
}

/** A stable hue per Soulseek username, so the same person looks the same everywhere. */
function hueOf(username: string) {
  let hash = 0
  for (const ch of username) hash = (hash * 31 + ch.codePointAt(0)!) >>> 0
  return hash % 360
}

/**
 * The person sharing a copy, as a small monogram on its cover's corner. Soulseek has
 * pictures, but fetching one means connecting to each person, so it's their initial.
 */
export function SharerAvatar({ username, className }: { username: string; className?: string }) {
  const initial = [...username.replace(/^[^\p{L}\p{N}]+/u, "")][0]?.toUpperCase() ?? "?"
  return (
    <span
      title={username}
      aria-hidden
      className={cn(
        "absolute right-1 bottom-1 flex size-5 items-center justify-center rounded-full text-[10.5px] leading-none font-semibold text-white ring-2 ring-background",
        className,
      )}
      style={{ background: `oklch(0.58 0.14 ${hueOf(username)})` }}
    >
      {initial}
    </span>
  )
}
