import { Link } from "@tanstack/react-router"
import {
  ArrowDownToLine,
  BadgeCheck,
  ExternalLink,
  Bell,
  BellRing,
  ChevronDown,
  CircleCheck,
  Search,
} from "lucide-react"
import { useState } from "react"

import { SectionHeader } from "@/components/section-header"
import { Cover } from "@/components/cover"
import { FailedLine, Starting } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { useExternalSource, useFetchWithCommand } from "@/lib/external"
import { formatTrackTime, plural } from "@/lib/format"
import { reasonOf } from "@/lib/optimistic"
import { useMe } from "@/lib/session"
import {
  type SoundcloudArtist,
  type SoundcloudTrack,
  useSetSoundcloudFollow,
  useSoundcloudArtist,
  useSoundcloudTrack,
} from "@/lib/soundcloud"
import { cn } from "@/lib/utils"

/** SoundCloud's cloud, simplified. */
export function SoundcloudGlyph({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden className={cn("size-4", className)}>
      <path
        fill="currentColor"
        d="M11.5 7.2c.7-.3 1.5-.5 2.3-.5 3 0 5.4 2.3 5.6 5.2 1.6.2 2.8 1.5 2.8 3.1 0 1.7-1.4 3.1-3.1 3.1h-7.6a.4.4 0 0 1-.4-.4V7.6c0-.2.1-.3.4-.4ZM9.3 8.4c.3 0 .5.2.5.5v9.3c0 .3-.2.5-.5.5s-.5-.2-.5-.5V8.9c0-.3.2-.5.5-.5Zm-2.2 1.5c.3 0 .5.2.5.5v7.8c0 .3-.2.5-.5.5s-.5-.2-.5-.5v-7.8c0-.3.2-.5.5-.5Zm-2.2.9c.3 0 .5.2.5.5v6.9c0 .3-.2.5-.5.5s-.5-.2-.5-.5v-6.9c0-.3.2-.5.5-.5Zm-2.2 2c.3 0 .5.2.5.5v4.9c0 .3-.2.5-.5.5s-.5-.2-.5-.5v-4.9c0-.3.2-.5.5-.5ZM.5 14.3c.3 0 .5.2.5.5v2.5c0 .3-.2.5-.5.5s-.5-.2-.5-.5v-2.5c0-.3.2-.5.5-.5Z"
      />
    </svg>
  )
}

function when(at: number | null) {
  if (!at) return null
  const days = Math.floor((Date.now() / 1000 - at) / 86_400)
  if (days < 1) return "today"
  if (days < 2) return "yesterday"
  if (days < 30) return `${days} days ago`
  return new Date(at * 1000).toLocaleDateString(undefined, { month: "short", year: "numeric" })
}

/**
 * An artist's SoundCloud on their page: who they are there, what they posted
 * lately, and a follow that puts new tracks on the wishlist. Hidden when delune
 * can't find an account that's clearly theirs.
 */
export function SoundcloudSection({ artist }: { artist: string }) {
  const found = useSoundcloudArtist(artist)
  if (!found.data) return null
  return <Profile artist={found.data} />
}

function Profile({ artist: a }: { artist: SoundcloudArtist }) {
  const me = useMe()
  const follow = useSetSoundcloudFollow()
  const [showAll, setShowAll] = useState(false)
  const tracks = showAll ? a.recent : a.recent.slice(0, 4)

  return (
    <section className="mt-section">
      <SectionHeader
        title={
          <span className="flex items-center gap-2">
            <SoundcloudGlyph className="size-6" /> On SoundCloud
          </span>
        }
      />
      {/* Flat, like every other section: no card around it. */}
      <div>
        <div className="flex flex-wrap items-center gap-inline py-row">
          <Cover src={a.avatar} alt="" className="cover-row rounded-full" />
          <div className="min-w-0 flex-1">
            <p className="flex items-center gap-2 truncate type-row-title font-semibold">
              {a.name}
              {a.verified && <BadgeCheck className="size-4 shrink-0 text-brand-soundcloud" aria-label="Verified" />}
            </p>
            <p className="type-detail text-muted-foreground">
              {plural(a.tracks, "track")}
            </p>
          </div>
          <div className="flex w-full gap-2 sm:w-auto">
            {me.permissions.download && (
              <Button
                variant="outline"
                className={cn(
                  "flex-1 sm:flex-none",
                  a.following && "border-brand-soundcloud/40 bg-brand-soundcloud/10 text-brand-soundcloud hover:bg-brand-soundcloud/15",
                )}
                disabled={follow.isPending}
                aria-pressed={a.following}
                onClick={() => follow.mutate({ artist: a.following ? String(a.id) : a.permalink, on: !a.following })}
              >
                {follow.isPending ? <Spinner /> : a.following ? <BellRing /> : <Bell />}
                {a.following ? "Following new tracks" : "Follow new tracks"}
              </Button>
            )}
            <Button
              variant="ghost"
              className="flex-1 sm:flex-none"
              nativeButton={false}
              render={<a href={a.url} target="_blank" rel="noreferrer" />}
            >
              <ExternalLink /> Open
            </Button>
          </div>
        </div>
        {tracks.length > 0 && (
          <ul className="border-t">
            {tracks.map((track) => (
              <TrackRow key={track.id} track={track} artist={a.name} />
            ))}
          </ul>
        )}
        {a.recent.length > 4 && (
          <div className="border-t pt-2">
            <Button variant="ghost" size="sm" className="w-full" onClick={() => setShowAll((v) => !v)}>
              {showAll ? "Fewer" : `${a.recent.length - 4} more`}
              <ChevronDown className={cn("transition-transform", showAll && "rotate-180")} />
            </Button>
          </div>
        )}
      </div>
    </section>
  )
}

function TrackRow({ track, artist }: { track: SoundcloudTrack; artist: string }) {
  const [open, setOpen] = useState(false)
  const meta = [when(track.published_at), track.duration_secs ? formatTrackTime(track.duration_secs) : null]
    .filter(Boolean)
    .join(", ")
  return (
    <li className={cn("rounded-xl", open && "bg-accent/40")}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left outline-none hover:bg-accent/40 focus-visible:bg-accent/40"
      >
        <Cover src={track.artwork} alt="" className="cover-small" />
        <span className="min-w-0 flex-1">
          <span className="block truncate type-body">{track.title}</span>
          {meta && <span className="block type-footnote text-muted-foreground">{meta}</span>}
        </span>
        <ChevronDown
          className={cn("size-4 shrink-0 text-muted-foreground transition-transform", open && "rotate-180")}
        />
      </button>
      {open && <TrackActions track={track} artist={artist} />}
    </li>
  )
}

/** What can be done with one track: find it, hear it, and get it if it's free. */
function TrackActions({ track, artist }: { track: SoundcloudTrack; artist: string }) {
  const me = useMe()
  const detail = useSoundcloudTrack(track.url)
  const external = useExternalSource(me.permissions.settings)
  const fetch = useFetchWithCommand()
  const free = detail.data?.free_download
  // SoundCloud's own download button can be fetched by an admin's command; other
  // free downloads sit behind the artist's own page.
  const fetchable = free && free === detail.data?.url && external.data?.enabled

  return (
    <div className="flex flex-wrap items-center gap-2 px-3 pt-1 pb-3 pl-17">
      <Button
        size="sm"
        variant="outline"
        nativeButton={false}
        render={
          <Link
            to="/"
            search={{
              q: track.title.toLowerCase().includes(artist.toLowerCase()) ? track.title : `${artist} ${track.title}`,
            }}
          />
        }
      >
        <Search /> Soulseek
      </Button>
      {detail.isPending ? (
        <span className="flex items-center gap-2 px-2 type-footnote text-muted-foreground">
          <Spinner className="size-3.5" /> Checking for a free download
        </span>
      ) : free ? (
        fetchable ? (
          fetch.isPending || fetch.isSuccess ? (
            <Button size="sm" variant="ghost" nativeButton={false} render={<Link to="/downloads" />}>
              {fetch.isPending ? <Starting /> : <CircleCheck />} Fetching for review
            </Button>
          ) : (
            <>
              <Button
                size="sm"
                onClick={() => fetch.mutate({ url: free, title: detail.data?.title ?? track.title, artist })}
              >
                <ArrowDownToLine /> Free download
              </Button>
              {fetch.isError && <FailedLine reason={reasonOf(fetch.error)} className="basis-full" />}
            </>
          )
        ) : (
          <Button size="sm" nativeButton={false} render={<a href={free} target="_blank" rel="noreferrer" />}>
            <ArrowDownToLine /> Free download
          </Button>
        )
      ) : null}
      <Button
        size="sm"
        variant="ghost"
        nativeButton={false}
        render={<a href={track.url} target="_blank" rel="noreferrer" />}
      >
        <ExternalLink /> Listen
      </Button>
    </div>
  )
}
