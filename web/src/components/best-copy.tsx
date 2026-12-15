import { Link } from "@tanstack/react-router"
import { Gem, LoaderCircle } from "lucide-react"

import { Button } from "@/components/ui/button"
import { ApiError } from "@/lib/api"
import { type HuntRequest, huntLabel, huntRequest, useHuntFor, useStartHunt } from "@/lib/hunts"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"

type Album = Partial<HuntRequest> & { artist: string; album: string }

/**
 * Get the best complete copy of an album: delune searches, downloads the best one,
 * checks every track and moves on to someone else's copy when one fails. While it's
 * going, the button says where it's got to.
 */
export function BestCopyButton({
  album,
  variant = "outline",
  className,
}: {
  album: Album
  variant?: "default" | "outline"
  className?: string
}) {
  const me = useMe()
  const hunt = useHuntFor(album.artist, album.album)
  const start = useStartHunt()
  if (!me.permissions.search || !me.permissions.download) return null

  if (hunt) {
    return (
      <Button
        variant="outline"
        className={cn("justify-start", className)}
        nativeButton={false}
        render={<Link to={hunt.status === "review" ? "/review" : "/downloads"} />}
      >
        {hunt.status === "review" || hunt.status === "needs-pick" ? (
          <Gem className="text-primary" />
        ) : (
          <LoaderCircle className="animate-spin text-primary" />
        )}
        {huntLabel(hunt)}
      </Button>
    )
  }
  return (
    <div className={className}>
      <Button
        variant={variant}
        className="w-full"
        disabled={start.isPending}
        onClick={() => start.mutate(huntRequest(album))}
      >
        {start.isPending ? <LoaderCircle className="animate-spin" /> : <Gem />} Get best copy
      </Button>
      {start.isError &&
        (start.error instanceof ApiError && start.error.code === "in-library" ? (
          <p className="mt-1.5 text-sm text-muted-foreground">
            Already in your library.{" "}
            <button
              type="button"
              className="font-medium text-foreground underline-offset-2 hover:underline"
              onClick={() => start.mutate(huntRequest({ ...album, again: true }))}
            >
              Get it again
            </button>
          </p>
        ) : (
          <p className="mt-1.5 text-sm text-destructive">{start.error.message}</p>
        ))}
    </div>
  )
}
