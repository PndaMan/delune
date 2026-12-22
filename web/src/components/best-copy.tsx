import { Link } from "@tanstack/react-router"
import { ArrowDownToLine, CircleCheck, Hand, LoaderCircle } from "lucide-react"

import { Button } from "@/components/ui/button"
import { ApiError, errorText } from "@/lib/api"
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
  size = "default",
  label = "Get best copy",
  className,
}: {
  album: Album
  variant?: "default" | "outline"
  size?: "default" | "sm"
  label?: string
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
        size={size}
        className={cn("justify-start", className)}
        nativeButton={false}
        render={<Link to={hunt.status === "review" ? "/review" : "/downloads"} />}
      >
        {hunt.status === "review" ? (
          <CircleCheck className="text-q-lossless" />
        ) : hunt.status === "needs-pick" ? (
          <Hand className="text-warning" />
        ) : (
          <LoaderCircle className="animate-spin text-muted-foreground" />
        )}
        {huntLabel(hunt)}
      </Button>
    )
  }
  return (
    <div className={className}>
      <Button
        variant={variant}
        size={size}
        className="w-full"
        disabled={start.isPending}
        onClick={() => start.mutate(huntRequest(album))}
      >
        {start.isPending ? <LoaderCircle className="animate-spin" /> : <ArrowDownToLine />} {label}
      </Button>
      {start.isError &&
        (start.error instanceof ApiError && start.error.code === "in-library" ? (
          <p className="mt-1.5 flex items-center gap-3 type-detail text-q-lossless">
            In library
            <Button variant="outline" size="sm" onClick={() => start.mutate(huntRequest({ ...album, again: true }))}>
              Get again
            </Button>
          </p>
        ) : (
          <p className="mt-1.5 type-detail text-destructive">{errorText(start.error)}</p>
        ))}
    </div>
  )
}
