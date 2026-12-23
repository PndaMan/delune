import { Check, CircleMinus, X } from "lucide-react"
import { useEffect, useRef, useState } from "react"

import { AlbumRowLink } from "@/components/album-row-link"
import { Cover } from "@/components/cover"
import { SectionHeader } from "@/components/section-header"
import { FailedLine, StartingRow } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { useArtwork } from "@/lib/artwork"
import { isStarting, useStartOf } from "@/lib/optimistic"
import { type MusicRequest, REQUEST_STATUS, useDecideRequest, useRemoveRequest, useRequests } from "@/lib/requests"
import { personName, useMe } from "@/lib/session"
import { cn } from "@/lib/utils"

const lowerFirst = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

/**
 * Albums people asked for: theirs, or everyone's for people who approve. `focus` (a request's
 * notification, `/downloads?requests`) scrolls here and focuses it once they've loaded.
 */
export function RequestsSection({ focus = false }: { focus?: boolean }) {
  const requests = useRequests()
  const items = requests.data ?? []
  const section = useRef<HTMLElement>(null)
  const shown = items.length > 0
  const focused = useRef(false)
  useEffect(() => {
    if (!focus || !shown || focused.current || !section.current) return
    focused.current = true
    section.current.scrollIntoView({ block: "start", behavior: "smooth" })
    section.current.focus({ preventScroll: true })
  }, [focus, shown])
  if (!shown) return null

  return (
    <section
      ref={section}
      id="requests"
      tabIndex={-1}
      aria-label="Requests"
      className="mt-section scroll-mt-24 outline-none"
    >
      <SectionHeader title="Requests" />
      <ul>
        {items.map((request) => (
          <RequestRow key={request.id} request={request} />
        ))}
      </ul>
    </section>
  )
}

function RequestRow({ request }: { request: MusicRequest }) {
  const me = useMe()
  // The server sends a cover; older servers didn't, so look one up then.
  const artwork = useArtwork(request.cover ? null : request.artist, request.cover ? null : request.title)
  const decide = useDecideRequest()
  const remove = useRemoveRequest()
  const [declining, setDeclining] = useState(false)
  const [reason, setReason] = useState("")
  const mine = request.requested_by === me.username
  // A request just sent isn't on the server yet: nothing to decide or remove.
  const placeholder = request.id.startsWith("starting:")
  const canDecide = !placeholder && me.permissions.approve && request.status === "pending"
  // Approve and Decline show at once; if the server says no, the row goes back with why.
  const failure = useStartOf(["requests"], request.id)

  return (
    <li className="border-b last:border-b-0">
      <StartingRow starting={isStarting(request)} className="flex items-center gap-inline py-2">
        <AlbumRowLink artist={request.artist} title={request.title}>
        <Cover
          src={request.cover ?? artwork.data?.thumb}
          pending={!request.cover && artwork.isPending}
          alt=""
          className="cover-row"
        />
        <div className="min-w-0 flex-1">
          <p className="truncate type-row-title font-medium">{request.title}</p>
          {/* The artist, then where it's got to in its colour; the Approve button already says it's waiting. */}
          <p className="truncate type-detail text-muted-foreground">
            {request.artist ?? "Unknown artist"}
            {!mine && `, for ${personName(request.requested_by)}`}
            {!canDecide && (
              <>
                ,{" "}
                <span
                  className={cn(
                    request.status === "available" && "text-q-lossless",
                    request.status === "declined" && "text-warning",
                    request.status === "failed" && "text-destructive",
                  )}
                >
                  {request.status === "declined" && request.decided_by
                    ? `declined by ${personName(request.decided_by)}`
                    : lowerFirst(REQUEST_STATUS[request.status])}
                </span>
              </>
            )}
          </p>
          {/* Their note, or why not: words a person wrote for the other to read. */}
          {(request.reason || request.note) && (
            <p className="line-clamp-2 type-detail text-muted-foreground">
              {request.reason ?? `“${request.note}”`}
            </p>
          )}
        </div>
        </AlbumRowLink>
        <div className="flex shrink-0 items-center gap-1">
          {canDecide && !declining && (
            <>
              <Button
                variant="ghost"
                size="icon"
                aria-label="Decline"
                title="Decline"
                onClick={() => setDeclining(true)}
              >
                <X />
              </Button>
              <Button variant="outline" size="sm" onClick={() => decide.mutate({ id: request.id, approve: true })}>
                <Check /> Approve
              </Button>
            </>
          )}
          {!canDecide && !placeholder && (mine || me.permissions.approve) && (
            <Button
              variant="ghost"
              size="icon"
              aria-label="Remove"
              title="Remove"
              onClick={() => remove(request.id)}
            >
              <CircleMinus />
            </Button>
          )}
        </div>
      </StartingRow>
      {declining && (
        <form
          className="mb-3 flex flex-wrap items-center gap-2 rounded-xl bg-destructive/8 px-3 py-2"
          onSubmit={(e) => {
            e.preventDefault()
            setDeclining(false)
            decide.mutate({ id: request.id, approve: false, reason })
          }}
        >
          <input
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            placeholder="Why not? They'll see it"
            maxLength={500}
            className="h-9 min-w-0 flex-1 rounded-lg border bg-background/60 px-3 type-row-title outline-none focus:border-primary/50"
          />
          <Button type="button" variant="ghost" size="sm" onClick={() => setDeclining(false)}>
            Keep it
          </Button>
          <Button type="submit" variant="destructive" size="sm">
            Decline
          </Button>
        </form>
      )}
      {failure.reason && <FailedLine className="pb-3" reason={failure.reason} onDismiss={failure.dismiss} />}
    </li>
  )
}
