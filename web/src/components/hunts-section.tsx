import { Link, useNavigate } from "@tanstack/react-router"
import {
  ArrowDownToLine,
  ChevronDown,
  CircleMinus,
  Ellipsis,
  ExternalLink,
  Inbox,
  PackageOpen,
  RotateCw,
  Search,
  X,
} from "lucide-react"
import { Fragment, useState } from "react"

import { AlbumRowLink } from "@/components/album-row-link"
import { Cover } from "@/components/cover"
import { SectionHeader } from "@/components/section-header"
import { SharerAvatar } from "@/components/source-marks"
import { FailedLine, StartingRow } from "@/components/starting"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Spinner } from "@/components/ui/spinner"
import { useArtwork } from "@/lib/artwork"
import { plural } from "@/lib/format"
import { type MenuItem, type Primary, type Tried, huntPlan } from "@/lib/hunt-plan"
import {
  type Hunt,
  type HuntOption,
  fetchWithName,
  huntControls,
  isActive,
  isBusy,
  useFetchWith,
  useStopHunt,
} from "@/lib/hunts"
import { useDeclineFree, useGetFree, usePickCopy, useRetryHunt } from "@/lib/hunt-starts"
import { useShownHunts } from "@/lib/hunt-view"
import { useFetchWithIntegration } from "@/lib/integrations"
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
  const me = useMe()
  // Only what the server would take from this person: someone who may only ask sees where it is.
  const controls = huntControls(me, hunt)
  const [showingLossy, setShowingLossy] = useState(false)
  const [showingTried, setShowingTried] = useState(false)
  const requester = requesterLabel(me, hunt.requested_by)
  // Search again, Get and Not now show on the row at once; if one didn't go, its reason is the
  // row's one reason line.
  const failure = useStartOf(["hunts"], startKey(hunt.id))
  const starting = isStarting(hunt)
  const plan = huntPlan(hunt, me, fetchWithName(me), failure.reason, me.permissions.settings ? (me.integrations ?? []) : [])
  const menu = plan.menu.filter((item) => item.kind !== "stop" || canRemove(me, hunt.requested_by))

  return (
    <li className="border-b last:border-b-0">
      <StartingRow
        starting={starting}
        className="flex flex-wrap items-center gap-x-inline gap-y-2 py-2 sm:flex-nowrap"
      >
        {/* Phones: cover and words on one line, the button under them. They open the album. */}
        <AlbumRowLink artist={hunt.artist} title={hunt.album}>
          <Cover
            src={hunt.cover ?? artwork.data?.thumb}
            pending={!hunt.cover && artwork.isPending}
            alt=""
            className="cover-row"
          />
          <div className="min-w-0 flex-1">
            <p className="truncate type-row-title font-medium">{hunt.album}</p>
            {/* The artist, then where the hunt is, in its colour: one line, as on the wishlist. */}
            <p className="truncate type-detail text-muted-foreground">
              {hunt.artist}
              {requester && `, for ${personName(requester)}`},{" "}
              <span
                className={cn(
                  hunt.status === "review" || hunt.free_offer
                    ? "text-q-lossless"
                    : controls.waitsOnYou
                      ? "text-warning"
                      : undefined,
                )}
              >
                {isBusy(hunt) && !hunt.free_offer && <Spinner className="mr-1 inline size-3.5 align-[-2px]" />}
                {lowerFirst(plan.status)}
              </span>
            </p>
            {/* Why, once, in plain words. */}
            {plan.reason && !plan.reason.failed && (
              <p className="truncate type-detail text-muted-foreground">{plan.reason.text}</p>
            )}
          </div>
        </AlbumRowLink>
        {!starting && menu.length > 0 && (
          <HuntMenu hunt={hunt} items={menu} onLossy={() => setShowingLossy(true)} />
        )}
        {!starting && plan.primary.kind !== "none" && !(plan.primary.kind === "get-lossy" && showingLossy) && (
          <div className="flex shrink-0 max-sm:w-full max-sm:pl-17">
            <PrimaryButton hunt={hunt} primary={plan.primary} onLossy={() => setShowingLossy(true)} />
          </div>
        )}
      </StartingRow>
      {plan.reason?.failed && (
        <FailedLine className="pb-3 pl-17" reason={plan.reason.text} onDismiss={failure.dismiss} />
      )}

      {(controls.pick || (controls.anyway && showingLossy)) && (
        <ul className="divide-y divide-border/60 pl-17">
          {hunt.options.map((option) => (
            <OptionRow key={option.candidate.id} hunt={hunt} option={option} />
          ))}
        </ul>
      )}

      {plan.triedCount > 0 && (
        <div className="pl-17">
          <button
            type="button"
            onClick={() => setShowingTried((o) => !o)}
            aria-expanded={showingTried}
            className="flex w-full items-center gap-2 py-3 text-left type-detail text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            Tried {plural(plan.triedCount, "copy", "copies")}
            <ChevronDown className={cn("ml-auto size-4 transition-transform", showingTried && "rotate-180")} />
          </button>
          {showingTried && (
            <ul className="space-y-2 pb-4">
              {plan.tried.map((group) => (
                <TriedRow key={group.why || group.names.join()} group={group} />
              ))}
            </ul>
          )}
        </div>
      )}
    </li>
  )
}

const albumOf = (hunt: Hunt) => ({ artist: hunt.artist, album: hunt.album, year: hunt.year, cover: hunt.cover })

/** The row's one button, chosen by the hunt's state (`huntPlan`). */
function PrimaryButton({ hunt, primary, onLossy }: { hunt: Hunt; primary: Primary; onLossy: () => void }) {
  const retry = useRetryHunt()
  const getFree = useGetFree()
  const fetch = useFetchWith()
  switch (primary.kind) {
    case "none":
      return null
    case "review":
      return (
        <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/review" />}>
          <Inbox /> Review
        </Button>
      )
    case "get-free":
      return (
        <Button variant="outline" size="sm" onClick={() => getFree.mutate(hunt.id)}>
          <ArrowDownToLine /> Get
        </Button>
      )
    case "open-bandcamp":
      return (
        <Button
          variant="outline"
          size="sm"
          nativeButton={false}
          render={<a href={hunt.free_offer?.url} target="_blank" rel="noreferrer" />}
        >
          <ExternalLink /> Open in Bandcamp
        </Button>
      )
    case "fetch":
      return (
        <Button variant="outline" size="sm" disabled={fetch.isPending} onClick={() => fetch.mutate({ hunt, album: albumOf(hunt) })}>
          {fetch.isPending ? <Spinner /> : <PackageOpen />} Fetch with {primary.name}
        </Button>
      )
    case "search-again":
      return (
        <Button variant="outline" size="sm" onClick={() => retry.mutate(hunt.id)}>
          <RotateCw /> Search again
        </Button>
      )
    case "get-lossy":
      return (
        <Button variant="outline" size="sm" onClick={onLossy}>
          <ArrowDownToLine /> Get a lossy copy
        </Button>
      )
  }
}

/** ⋯: only what applies, Stop last. */
function HuntMenu({ hunt, items, onLossy }: { hunt: Hunt; items: MenuItem[]; onLossy: () => void }) {
  const retry = useRetryHunt()
  const fetch = useFetchWith()
  const fetchWith = useFetchWithIntegration()
  const declineFree = useDeclineFree()
  const stop = useStopHunt()
  const navigate = useNavigate()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={`More for ${hunt.album}`}
        render={<Button variant="ghost" size="icon" className="text-muted-foreground sm:order-last" />}
      >
        <Ellipsis />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-48">
        {items.map((item) => {
          switch (item.kind) {
            case "search-again":
              return (
                <DropdownMenuItem key={item.kind} onClick={() => retry.mutate(hunt.id)}>
                  <RotateCw /> Search again
                </DropdownMenuItem>
              )
            case "fetch":
            case "fetch-again":
              return (
                <DropdownMenuItem key={item.kind} onClick={() => fetch.mutate({ hunt, album: albumOf(hunt) })}>
                  <PackageOpen /> {item.kind === "fetch" ? `Fetch with ${item.name}` : `Try ${item.name} again`}
                </DropdownMenuItem>
              )
            case "fetch-with":
              return (
                <DropdownMenuItem
                  key={`${item.kind}-${item.provider}`}
                  onClick={() => fetchWith.mutate({ hunt, provider: item.provider })}
                >
                  <PackageOpen /> Fetch with {item.name}
                </DropdownMenuItem>
              )
            case "find-on-soulseek":
              return (
                <DropdownMenuItem
                  key={item.kind}
                  onClick={() => void navigate({ to: "/", search: { q: `${hunt.artist} ${hunt.album}` } })}
                >
                  <Search /> Find on Soulseek
                </DropdownMenuItem>
              )
            case "get-lossy":
              return (
                <DropdownMenuItem key={item.kind} onClick={onLossy}>
                  <ArrowDownToLine /> Get a lossy copy
                </DropdownMenuItem>
              )
            case "not-now":
              return (
                <DropdownMenuItem key={item.kind} onClick={() => declineFree.mutate(hunt.id)}>
                  <CircleMinus /> Not now
                </DropdownMenuItem>
              )
            case "stop":
              return (
                <Fragment key={item.kind}>
                  {items.length > 1 && <DropdownMenuSeparator />}
                  <DropdownMenuItem variant="destructive" onClick={() => stop(hunt.id)}>
                    <X /> Stop
                  </DropdownMenuItem>
                </Fragment>
              )
          }
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** One reason, and everyone it was ("anna, bob, carl", offline). */
function TriedRow({ group }: { group: Tried }) {
  return (
    <li className="flex min-w-0 items-baseline gap-2 type-detail">
      <span className="min-w-0 truncate font-medium">{group.names.join(", ")}</span>
      {group.why && <span className="shrink-0 text-muted-foreground">{group.why}</span>}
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
