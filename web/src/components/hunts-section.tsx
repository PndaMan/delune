import { ArrowDownToLine, ChevronDown, ExternalLink, LoaderCircle, RotateCw, X } from "lucide-react"
import { useState } from "react"

import { ConfirmStrip } from "@/components/confirm-strip"
import { Cover } from "@/components/cover"
import { SectionHeader } from "@/components/section-header"
import { SharerAvatar } from "@/components/source-marks"
import { FailedLine, StartingRow } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { useArtwork } from "@/lib/artwork"
import { plural } from "@/lib/format"
import {
  type Hunt,
  type HuntAttempt,
  type HuntOption,
  freeLabel,
  huntLabel,
  isActive,
  mayGetFree,
  useStopHunt,
} from "@/lib/hunts"
import { useDeclineFree, useGetFree, usePickCopy, useRetryHunt } from "@/lib/hunt-starts"
import { useShownHunts } from "@/lib/hunt-view"
import { isStarting, startKey, useStartOf } from "@/lib/optimistic"
import { TIER_TEXT, tierOf } from "@/lib/quality"
import { canRemove } from "@/lib/roles"
import { personName, requesterLabel, useMe } from "@/lib/session"
import { cn } from "@/lib/utils"

/** "Pick a copy" after a comma reads "Mitski, pick a copy"; "No FLAC" keeps its capitals. */
const lowerFirst = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

/** Albums delune is getting the best copy of, and where each has got to. */
export function HuntsSection() {
  const going = (useShownHunts() ?? []).filter(isActive)
  if (!going.length) return null
  // Ones waiting on a choice first, then newest.
  going.sort((a, b) => Number(b.status === "needs-pick") - Number(a.status === "needs-pick") || b.created_at - a.created_at)

  return (
    <section className="mt-10">
      <SectionHeader title="Best copies" />
      <ul>
        {going.map((hunt) => (
          <HuntRow key={hunt.id} hunt={hunt} />
        ))}
      </ul>
    </section>
  )
}

function HuntRow({ hunt }: { hunt: Hunt }) {
  const artwork = useArtwork(hunt.artist, hunt.album)
  const stop = useStopHunt()
  const retry = useRetryHunt()
  const me = useMe()
  const [open, setOpen] = useState(hunt.status === "needs-pick")
  const [anyway, setAnyway] = useState(false)
  const lossy = hunt.no_flac && hunt.status === "watching" && hunt.options.length > 0
  const requester = requesterLabel(me, hunt.requested_by)
  const tried = hunt.attempts.filter((a) => a.outcome !== "running" && a.outcome !== "ready")
  const busy = hunt.status === "searching" || hunt.status === "downloading" || hunt.status === "checking"
  const canRetry = hunt.status === "needs-pick" || hunt.status === "watching"
  const getFree = useGetFree()
  const declineFree = useDeclineFree()
  const offer = hunt.free_offer
  // Search again, Get and Not now show on the row at once; if one didn't go, why.
  const failure = useStartOf(["hunts"], startKey(hunt.id))
  const starting = isStarting(hunt)
  // A hunt just asked for isn't on the server yet: nothing to stop or search again.
  const placeholder = hunt.id.startsWith("starting:")
  // Stopping throws away a copy downloading now, so that asks first; otherwise it just goes.
  const [confirmingStop, setConfirmingStop] = useState(false)
  const stopNow = () => {
    setConfirmingStop(false)
    stop.mutate(hunt.id)
  }

  return (
    <li className="border-b last:border-b-0">
      <StartingRow
        starting={starting}
        className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 sm:flex-nowrap"
      >
        <Cover
          src={hunt.cover ?? artwork.data?.thumb}
          pending={!hunt.cover && artwork.isPending}
          alt=""
          className="size-14 rounded-xl sm:size-16"
        />
        {/* Phones: cover and words on one line, the buttons under them. */}
        <div className="min-w-0 flex-1">
          <p className="truncate type-row-title font-medium">{hunt.album}</p>
          {/* The artist, then where the hunt is, in its colour: one line, as on the wishlist. */}
          <p className="truncate type-detail text-muted-foreground">
            {hunt.artist}
            {requester && `, for ${personName(requester)}`},{" "}
            <span
              className={cn(
                hunt.status === "review" || offer
                  ? "text-q-lossless"
                  : hunt.status === "needs-pick"
                    ? "text-warning"
                    : undefined,
              )}
            >
              {busy && !offer && <LoaderCircle className="mr-1 inline size-3.5 animate-spin align-[-2px]" />}
              {lowerFirst(offer ? freeLabel(offer) : huntLabel(hunt))}
            </span>
          </p>
          {/* A sentence from the server (why it's waiting): yours to read, so it may take two lines. */}
          {hunt.message && !offer && <p className="line-clamp-2 type-detail text-muted-foreground">{hunt.message}</p>}
        </div>
        {!placeholder && canRemove(me, hunt.requested_by) && (
          <Button
            variant="ghost"
            size="icon"
            className="sm:order-last"
            aria-label={`Stop getting ${hunt.album}`}
            onClick={() => (hunt.status === "downloading" ? setConfirmingStop(true) : stopNow())}
          >
            <X />
          </Button>
        )}
        {!starting && (lossy || canRetry) && (
        <div className="flex shrink-0 gap-2 max-sm:w-full max-sm:pl-[4.5rem]">
          {lossy && (
            <Button variant="outline" size="sm" aria-expanded={anyway} onClick={() => setAnyway((a) => !a)}>
              Get anyway
            </Button>
          )}
          {canRetry && (
            <Button variant="outline" size="sm" onClick={() => retry.mutate(hunt.id)}>
              <RotateCw /> Search again
            </Button>
          )}
        </div>
        )}
      </StartingRow>
      {offer && !starting && mayGetFree(me, hunt) && (
        <div className="-mt-1 flex gap-2 pb-3 pl-[4.5rem] sm:pl-[5rem]">
          {offer.source === "internet-archive" ? (
            <Button variant="outline" size="sm" onClick={() => getFree.mutate(hunt.id)}>
              <ArrowDownToLine /> Get
            </Button>
          ) : (
            <Button
              variant="outline"
              size="sm"
              nativeButton={false}
              render={<a href={offer.url} target="_blank" rel="noreferrer" />}
            >
              <ExternalLink /> Open in Bandcamp
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={() => declineFree.mutate(hunt.id)}>
            Not now
          </Button>
        </div>
      )}
      {confirmingStop && (
        <ConfirmStrip
          className="border-t"
          question={`Stop getting ${hunt.album}? The copy downloading now goes too.`}
          action="Stop"
          onCancel={() => setConfirmingStop(false)}
          onConfirm={stopNow}
        />
      )}
      {failure.reason && (
        <FailedLine className="pb-3 pl-[4.5rem] sm:pl-[5rem]" reason={failure.reason} onDismiss={failure.dismiss} />
      )}

      {(hunt.status === "needs-pick" || (lossy && anyway)) && hunt.options.length > 0 && (
        <ul className="divide-y divide-border/60 pl-[4.5rem] sm:pl-[5rem]">
          {hunt.options.map((option) => (
            <OptionRow key={option.candidate.id} hunt={hunt} option={option} />
          ))}
        </ul>
      )}

      {tried.length > 0 && (
        <div className="pl-[4.5rem] sm:pl-[5rem]">
          <button
            type="button"
            onClick={() => setOpen((o) => !o)}
            aria-expanded={open}
            className="flex w-full items-center gap-2 py-2.5 text-left type-detail text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            {plural(tried.length, "copy", "copies")} didn't work out
            <ChevronDown className={cn("ml-auto size-4 transition-transform", open && "rotate-180")} />
          </button>
          {open && (
            <ul className="space-y-2 pb-4">
              {tried.map((attempt) => (
                <AttemptRow key={`${attempt.job_id}${attempt.started_at}`} attempt={attempt} />
              ))}
            </ul>
          )}
        </div>
      )}
    </li>
  )
}

function AttemptRow({ attempt }: { attempt: HuntAttempt }) {
  return (
    <li className="flex items-start gap-3 type-detail">
      <span className="relative mt-0.5 size-5 shrink-0">
        {attempt.external ? (
          <ArrowDownToLine className="size-4 text-muted-foreground" />
        ) : (
          <SharerAvatar username={attempt.username || "?"} className="inset-0 ring-0" />
        )}
      </span>
      <span className="min-w-0">
        <span className="font-medium">{attempt.username || "Nobody"}</span>
        {attempt.quality_label && <span className="text-muted-foreground">, {attempt.quality_label}</span>}
        {attempt.reason && <span className="block text-muted-foreground">{attempt.reason}</span>}
      </span>
    </li>
  )
}

export function OptionRow({ hunt, option }: { hunt: Hunt; option: HuntOption }) {
  const pick = usePickCopy()
  const c = option.candidate
  const vars = { id: hunt.id, candidate_id: c.id }
  const failure = useStartOf(["hunts"], startKey(vars))
  return (
    <li className="flex items-center gap-3 py-3 sm:gap-4">
      <span className="relative size-5 shrink-0">
        <SharerAvatar username={c.username} className="inset-0 ring-0" />
      </span>
      <div className="min-w-0 flex-1">
        {/* Two lines at most, phones too: the copy, then whose it is and what's wrong with it. */}
        <p className="truncate type-detail tabular-nums">
          <span className={cn("font-semibold", TIER_TEXT[tierOf(c.quality)])}>{c.quality_label ?? "Unknown"}</span>
          <span className="text-muted-foreground">
            , {option.matched} of {option.expected} tracks
          </span>
        </p>
        <p className="truncate type-detail text-muted-foreground" title={option.problems.join(". ") || undefined}>
          {c.username}
          {option.problems.length > 0 && (
            <span className="text-warning">, {lowerFirst(option.problems.join(". "))}</span>
          )}
        </p>
        {failure.reason && <FailedLine reason={failure.reason} onRetry={() => pick.mutate(vars)} />}
      </div>
      {!failure.reason && (
        <Button variant="outline" size="sm" aria-label="Get this one" onClick={() => pick.mutate(vars)}>
          <span className="sm:hidden">Get</span>
          <span className="max-sm:hidden">Get this one</span>
        </Button>
      )}
    </li>
  )
}
