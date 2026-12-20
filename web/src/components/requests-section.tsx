import { Check, Trash2, X } from "lucide-react"
import { useState } from "react"

import { Cover } from "@/components/cover"
import { SectionHeader } from "@/components/section-header"
import { FailedLine, StartingRow } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { useArtwork } from "@/lib/artwork"
import { isStarting, useStartOf } from "@/lib/optimistic"
import { type MusicRequest, REQUEST_STATUS, useDecideRequest, useRemoveRequest, useRequests } from "@/lib/requests"
import { personName, useMe } from "@/lib/session"
import { cn } from "@/lib/utils"

/** Albums people asked for: theirs, or everyone's for people who approve. */
export function RequestsSection() {
  const requests = useRequests()
  const items = requests.data ?? []
  if (!items.length) return null

  return (
    <section className="mt-10">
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
      <StartingRow starting={isStarting(request)} className="flex items-center gap-4 py-3">
        <Cover
          src={request.cover ?? artwork.data?.thumb}
          pending={!request.cover && artwork.isPending}
          alt=""
          className="size-14 rounded-xl sm:size-16"
        />
        <div className="min-w-0 flex-1">
          <p className="truncate text-[16px] font-semibold">{request.title}</p>
          <p className="truncate text-sm text-muted-foreground">
            {request.artist ?? "Unknown artist"}
            {!mine && <span className="text-muted-foreground/70">, for {personName(request.requested_by)}</span>}
          </p>
          {/* The Approve button already says it's waiting. */}
          {!canDecide && (
          <p
            className={cn(
              "mt-1.5 text-[13.5px]",
              request.status === "available" && "text-q-lossless",
              (request.status === "declined" || request.status === "failed") && "text-destructive",
              request.status === "pending" && "text-q-hires",
            )}
          >
            {request.status === "declined" && request.decided_by
              ? `Declined by ${personName(request.decided_by)}`
              : REQUEST_STATUS[request.status]}
          </p>
          )}
          {request.note && <p className="mt-1 truncate text-[13.5px] text-muted-foreground">“{request.note}”</p>}
          {request.reason && <p className="mt-1 text-[13.5px] text-muted-foreground">{request.reason}</p>}
        </div>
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
              disabled={remove.isPending}
              onClick={() => remove.mutate(request.id)}
            >
              <Trash2 />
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
            className="h-9 min-w-0 flex-1 rounded-lg border bg-background/60 px-3 text-[14px] outline-none focus:border-primary/50"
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
