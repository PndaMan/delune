import { ThumbsDown } from "lucide-react"

import { Cover } from "@/components/cover"
import { Button } from "@/components/ui/button"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import type { Seed } from "@/lib/api.generated"
import { type Dismissible, useNotForMe } from "@/lib/not-for-me"
import { cn } from "@/lib/utils"

/**
 * The round thumbs-down (round 2): on a card's cover, it shows on hover or focus (always on touch);
 * beside an album page's actions, it's one of its icon buttons.
 */
export function NotForMeButton({ item, look }: { item: Dismissible; look: "card" | "action" }) {
  const notForMe = useNotForMe()
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="outline"
            size={look === "action" ? "icon-action" : "icon"}
            aria-label="Not for me"
            onClick={() => notForMe(item)}
            className={cn(
              look === "card" &&
                "absolute top-2 right-2 rounded-full border-white/15 bg-black/55 text-white backdrop-blur-md hover:bg-black/70 hover:text-white dark:bg-black/55 dark:hover:bg-black/70",
              look === "card" &&
                "opacity-0 transition-opacity group-hover/card:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100",
            )}
          />
        }
      >
        <ThumbsDown />
      </TooltipTrigger>
      <TooltipContent>Not for me</TooltipContent>
    </Tooltip>
  )
}

/** "Similar to:" and the albums of yours a pick came from, each with its cover (iOS SimilarTo). */
export function SimilarTo({ titles, seeds, className }: { titles: string[]; seeds: Seed[]; className?: string }) {
  const shown = titles.slice(0, 2)
  if (!shown.length) return null
  return (
    <p className={cn("flex min-w-0 items-center gap-2 type-footnote text-muted-foreground", className)}>
      <span className="shrink-0">Similar to:</span>
      {shown.map((title) => {
        const seed = seeds.find((s) => s.album.toLowerCase() === title.toLowerCase())
        return (
          <span key={title} className="flex min-w-0 items-center gap-2">
            {seed && <Cover src={seed.cover ?? undefined} alt="" className="size-6 shrink-0 rounded-[5px]" />}
            <span className="truncate font-semibold text-foreground">{title}</span>
          </span>
        )
      })}
    </p>
  )
}
