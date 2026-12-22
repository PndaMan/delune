import { Link } from "@tanstack/react-router"
import { ArrowDownToLine, Check, CircleCheck, Hand, PackageOpen } from "lucide-react"

import { Button } from "@/components/ui/button"
import { ApiError, errorText } from "@/lib/api"
import {
  canFetch,
  fetchLeads,
  fetchWithName,
  type HuntRequest,
  huntLabel,
  huntRequest,
  useFetchWith,
  useHuntFor,
  useStartHunt,
} from "@/lib/hunts"
import { useCreateRequest, useRequests } from "@/lib/requests"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { Spinner } from "@/components/ui/spinner"

type Album = Partial<HuntRequest> & { artist: string; album: string }

/**
 * Get the best complete copy of an album: delune searches, downloads the best one,
 * checks every track and moves on to someone else's copy when one fails. While it's
 * going, the button says where it's got to. When Soulseek has nothing (`soulseekEmpty`, or
 * the hunt waits with nothing to pick), "Fetch with <downloader>" follows for people who may
 * use the server's outside downloader.
 */
export function BestCopyButton({
  album,
  variant = "outline",
  size = "default",
  label = "Get best copy",
  className,
  soulseekEmpty = false,
}: {
  album: Album
  variant?: "default" | "outline"
  size?: "default" | "sm" | "action"
  label?: string
  className?: string
  soulseekEmpty?: boolean
}) {
  const me = useMe()
  const hunt = useHuntFor(album.artist, album.album)
  const start = useStartHunt()
  if (!me.permissions.search || !me.permissions.download) {
    return me.permissions.request ? <AskForIt album={album} size={size} className={className} /> : null
  }
  const fetchWith = fetchWithName(me) && canFetch(hunt) && fetchLeads(hunt, soulseekEmpty)

  if (hunt) {
    return (
      <div className={cn("flex flex-col gap-inline", className)}>
        <Button
          variant="outline"
          size={size}
          className="justify-start"
          nativeButton={false}
          render={<Link to={hunt.status === "review" ? "/review" : "/downloads"} />}
        >
          {hunt.status === "review" ? (
            <CircleCheck className="text-q-lossless" />
          ) : hunt.status === "needs-pick" ? (
            <Hand className="text-warning" />
          ) : (
            <Spinner className="text-muted-foreground" />
          )}
          {huntLabel(hunt)}
        </Button>
        {fetchWith && <FetchWithButton album={album} size={size} />}
      </div>
    )
  }
  return (
    <div className={cn("flex flex-col gap-inline", className)}>
      <Button
        variant={fetchWith ? "outline" : variant}
        size={size}
        className="w-full"
        disabled={start.isPending}
        onClick={() => start.mutate(huntRequest(album))}
      >
        {start.isPending ? <Spinner /> : <ArrowDownToLine />} {label}
      </Button>
      {start.isError &&
        (start.error instanceof ApiError && start.error.code === "in-library" ? (
          <p className="mt-2 flex items-center gap-inline type-detail text-q-lossless">
            In library
            <Button variant="outline" size="sm" onClick={() => start.mutate(huntRequest({ ...album, again: true }))}>
              Get again
            </Button>
          </p>
        ) : (
          <p className="mt-2 type-detail text-destructive">{errorText(start.error)}</p>
        ))}
      {fetchWith && <FetchWithButton album={album} size={size} />}
    </div>
  )
}

/**
 * "Fetch with <downloader>": the server's outside downloader gets the album through its hunt, so
 * the hunt says where it is and what it gets waits in Review. Once per hunt.
 */
export function FetchWithButton({ album, size = "default" }: { album: Album; size?: "default" | "sm" | "action" }) {
  const me = useMe()
  const hunt = useHuntFor(album.artist, album.album)
  const fetch = useFetchWith()
  const name = fetchWithName(me)
  if (!name || !canFetch(hunt)) return null
  return (
    <div>
      <Button size={size} className="w-full" disabled={fetch.isPending} onClick={() => fetch.mutate({ hunt, album })}>
        {fetch.isPending ? <Spinner /> : <PackageOpen />} Fetch with {name}
      </Button>
      {fetch.isError && <p className="mt-2 type-detail text-destructive">{errorText(fetch.error)}</p>}
    </div>
  )
}

/**
 * For people who may ask but not download: files a request for the album, as Explore's "Ask for
 * it" does, in Get best copy's place. Once asked it says so and opens Downloads, where requests are.
 * An admin's approval gets the copy.
 */
function AskForIt({ album, size, className }: { album: Album; size: "default" | "sm" | "action"; className?: string }) {
  const me = useMe()
  const requests = useRequests()
  const create = useCreateRequest()
  const same = (a: string | null | undefined, b: string) => (a ?? "").toLowerCase() === b.toLowerCase()
  const asked = (requests.data ?? []).some(
    (r) =>
      r.requested_by === me.username &&
      r.status !== "declined" &&
      same(r.title, album.album) &&
      same(r.artist, album.artist),
  )
  if (asked) {
    return (
      <Button
        variant="outline"
        size={size}
        className={cn("justify-start", className)}
        nativeButton={false}
        render={<Link to="/downloads" />}
      >
        <Check className="text-muted-foreground" /> Asked
      </Button>
    )
  }
  return (
    <div className={className}>
      <Button
        size={size}
        className="w-full"
        disabled={create.isPending}
        onClick={() =>
          create.mutate({
            title: album.album,
            artist: album.artist,
            query: `${album.artist} ${album.album}`,
            link: null,
            download: null,
            quality_label: null,
            note: null,
            cover: album.cover ?? null,
          })
        }
      >
        {create.isPending ? <Spinner /> : <Hand />} Ask for it
      </Button>
      {create.isError && <p className="mt-2 type-detail text-destructive">{errorText(create.error)}</p>}
    </div>
  )
}
