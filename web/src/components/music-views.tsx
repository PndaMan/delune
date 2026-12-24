import { Link, useNavigate } from "@tanstack/react-router"
import { CircleCheck, Copy, Play, Quote, Search } from "lucide-react"
import { useEffect, useMemo, useState } from "react"

import { EmptyLine } from "@/components/empty-state"
import { BandcampOfferLine } from "@/components/bandcamp"
import { BestCopyButton } from "@/components/best-copy"
import { Cover } from "@/components/cover"
import { FollowButton } from "@/components/follow-button"
import { NotForMeButton, SimilarTo } from "@/components/not-for-me"
import { Button } from "@/components/ui/button"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { SkeletonLines, SkeletonRows } from "@/components/ui/skeleton"
import { useArtwork } from "@/lib/artwork"
import { suggestionFor } from "@/lib/explore-links"
import { albumParams } from "@/lib/library-checks"
import { formatRuntime, formatTrackTime } from "@/lib/format"
import { plainFrom, useAlbum, useLyrics } from "@/lib/music"
import { albumKey, useDismissed } from "@/lib/not-for-me"
import { useRememberOpened } from "@/lib/recent"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { useExplore } from "@/lib/watch"

export type AlbumRef = { artist: string | null; title: string }
export type TrackRef = { artist: string | null; title: string; album?: string | null; durationSecs?: number | null }

type MusicViews = {
  /** Open an album's page: its tracklist, whether you have it, and what to do about it. */
  openAlbum: (album: AlbumRef) => void
  /** Open one song's page: where it's from, how long it is, and its words. */
  openTrack: (track: TrackRef) => void
}

/**
 * Anywhere inside the app: `useMusicViews().openAlbum({ artist, title })`. Albums and
 * songs are content, so they open as pages you go back from (Apple Music), never
 * as a sheet over the page.
 */
export function useMusicViews(): MusicViews {
  const navigate = useNavigate()
  return useMemo(
    () => ({
      openAlbum: (album) => void navigate({ to: "/album/$artist/$title", params: albumParams(album.artist, album.title) }),
      openTrack: (track) =>
        void navigate({
          to: "/song/$artist/$title",
          params: albumParams(track.artist, track.title),
          search: {
            ...(track.album ? { album: track.album } : {}),
            ...(track.durationSecs ? { secs: Math.round(track.durationSecs) } : {}),
          },
        }),
    }),
    [navigate],
  )
}

/**
 * One album: cover, tracklist, whether it's in the library, and what to do next.
 * Shown inside a dialog in the app, and as a page when a link opens it directly.
 */
export function AlbumBody({
  album,
  onClose,
  onTrack,
}: {
  album: AlbumRef
  onClose?: () => void
  onTrack: (track: TrackRef) => void
}) {
  const info = useAlbum(album?.artist, album?.title ?? null)
  const artwork = useArtwork(album?.artist ?? null, album?.title ?? null)
  const cover = info.data?.cover ?? artwork.data?.cover ?? artwork.data?.thumb
  const title = info.data?.title ?? album?.title ?? ""
  const artist = info.data?.artist ?? album?.artist ?? null
  const owned = info.data?.in_library.state === "in-library"
  const playLink = owned ? info.data?.in_library.navidrome_link : null
  const remember = useRememberOpened()
  const known = info.data
  useEffect(() => {
    if (known) remember({ kind: "album", title: known.title, artist: known.artist ?? null, cover: cover ?? null })
  }, [known, cover, remember])
  const runtime = info.data?.tracks.reduce((total, track) => total + (track.duration_secs ?? 0), 0)
  // From Explore it also says what it's like, and offers Not for me (iOS AlbumView).
  const me = useMe()
  const explore = useExplore(me.permissions.search || me.permissions.request)
  const dismissed = useDismissed()
  const suggestion = !owned && artist && explore.data ? suggestionFor(explore.data, artist, title) : null
  const notForMe = !owned && !!artist && dismissed.has(albumKey(artist, title))

  return (
    <>
      {/* The same hero as a release (and as iOS): a big cover, the title, the artist, the facts, then one row of actions. */}
      <div
        className={cn(
          "flex shrink-0 flex-col items-center gap-group p-5 text-center transition-opacity duration-300 sm:flex-row sm:items-end sm:p-6 sm:text-left",
          notForMe && "opacity-25",
        )}
      >
        <Cover
          src={cover}
          pending={info.isPending}
          alt=""
          className="aspect-square w-[min(100%,300px)] rounded-2xl shadow-[0_24px_60px_-24px_rgb(0_0_0/0.9)] sm:w-52"
        />
        <div className="w-full min-w-0 flex-1">
          {/* A plain heading, so these bodies also work as pages outside a dialog. */}
          <h1 className="type-title leading-tight text-balance">{title}</h1>
          {artist && (
            <Link
              to="/artist/$name"
              params={{ name: artist }}
              onClick={onClose}
              className="mt-1 block truncate type-headline font-normal text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
            >
              {artist}
            </Link>
          )}
          <p className="mt-1 flex items-center justify-center gap-2 type-detail text-muted-foreground sm:justify-start">
            {owned && <CircleCheck className="size-4 text-q-lossless" aria-label="In library" />}
            {[info.data?.year, runtime ? formatRuntime(runtime) : null].filter(Boolean).join(", ")}
          </p>
          {!!suggestion?.because.length && (
            <SimilarTo
              titles={suggestion.because}
              seeds={explore.data?.seeds ?? []}
              className="mt-2 justify-center sm:justify-start"
            />
          )}
          <div className="mt-group flex items-start justify-center gap-2 sm:justify-start">
            {/* Owned: play it, Apple Music's first button on an album you have. Navidrome is where it plays. */}
            {owned && playLink && (
              <Button
                size="action"
                className="min-w-0 flex-1 sm:max-w-72"
                nativeButton={false}
                render={<a href={playLink} target="_blank" rel="noreferrer" />}
              >
                <Play className="fill-current" /> Play in Navidrome
              </Button>
            )}
            {artist && !owned && (
              <BestCopyButton
                album={{ artist, album: title, year: info.data?.year ?? null, cover: cover ?? null }}
                variant="default"
                size="action"
                className="min-w-0 flex-1 sm:max-w-72"
              />
            )}
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    variant="outline"
                    size="icon-action"
                    aria-label="Find on Soulseek"
                    nativeButton={false}
                    render={<Link to="/" search={{ q: [artist, title].filter(Boolean).join(" ") }} onClick={onClose} />}
                  />
                }
              >
                <Search />
              </TooltipTrigger>
              <TooltipContent>Find on Soulseek</TooltipContent>
            </Tooltip>
            {artist && info.data?.tracks.length ? <FollowButton artist={artist} album={title} iconOnly size="action" /> : null}
            {suggestion?.dismissible && !notForMe && <NotForMeButton item={suggestion} look="action" />}
          </div>
        </div>
      </div>

      <div className={cn("min-h-0 flex-1 overflow-y-auto transition-opacity duration-300", notForMe && "opacity-25")}>
        {info.isPending ? (
          <SkeletonRows count={8} art="number" className="px-5 py-2" />
        ) : info.data?.tracks.length ? (
          <ol className="p-2 sm:p-3">
            {info.data.tracks.map((track) => (
              <li key={`${track.position}-${track.title}`}>
                <button
                  type="button"
                  onClick={() =>
                    onTrack({
                      artist: track.artist ?? artist,
                      title: track.title,
                      album: title,
                      durationSecs: track.duration_secs,
                    })
                  }
                  className="flex min-h-11 w-full items-center gap-3 rounded-lg px-3 py-2 text-left outline-none hover:bg-accent/60 focus-visible:bg-accent/60"
                >
                  <span className="w-6 shrink-0 text-right type-footnote text-tertiary-foreground tabular-nums">
                    {track.position}
                  </span>
                  <span className="min-w-0 flex-1 truncate type-detail">{track.title}</span>
                  <span className="shrink-0 type-footnote text-muted-foreground tabular-nums">
                    {formatTrackTime(track.duration_secs)}
                  </span>
                </button>
              </li>
            ))}
          </ol>
        ) : (
          <EmptyLine className="px-5">No tracklist</EmptyLine>
        )}
      </div>

      {!owned && <BandcampOfferLine artist={artist} title={title} />}
    </>
  )
}

/** Lyrics arrive as lines; blank lines are where one verse ends and the next begins. */
function verses(lines: string[]) {
  const found: string[][] = [[]]
  for (const line of lines) {
    if (line.trim()) found[found.length - 1].push(line)
    else if (found[found.length - 1].length) found.push([])
  }
  return found.filter((verse) => verse.length)
}

/**
 * One song: its cover, where it's from, and its words set to be read — verse by
 * verse in a narrow column, with the album art washed in behind the title.
 */
export function SongBody({ track, onClose }: { track: TrackRef; onClose?: () => void }) {
  const lyrics = useLyrics(track.artist, track.title, track.durationSecs)
  const artwork = useArtwork(track.artist, track.album ?? track.title)
  const cover = artwork.data?.cover ?? artwork.data?.thumb
  const lines = lyrics.data ? plainFrom(lyrics.data) : []
  const [copied, setCopied] = useState(false)

  const copy = () => {
    // Only say "Copied" once it really was: the clipboard can be refused.
    navigator.clipboard
      ?.writeText(`${track.title}\n${track.artist ?? ""}\n\n${lines.join("\n")}`.trim())
      .then(() => {
        setCopied(true)
        window.setTimeout(() => setCopied(false), 2000)
      })
      .catch(() => setCopied(false))
  }

  return (
    <>
      <div className="relative shrink-0 overflow-hidden border-b">
        {cover && (
          <div
            className="pointer-events-none absolute inset-0 scale-125 bg-cover bg-center opacity-20 blur-2xl"
            style={{ backgroundImage: `url(${cover})` }}
            aria-hidden
          />
        )}
        <div className="relative flex gap-4 p-5 pr-14 sm:p-6 sm:pr-14">
          <Cover src={cover} pending={artwork.isPending} alt="" className="size-16 shrink-0 rounded-xl sm:size-20" />
          <div className="min-w-0 flex-1">
            <h1 className="type-title leading-tight text-balance">{track.title}</h1>
            <p className="mt-1 type-headline font-normal text-muted-foreground">
              {track.artist && (
                <Link
                  to="/artist/$name"
                  params={{ name: track.artist }}
                  onClick={onClose}
                  className="underline-offset-4 hover:text-foreground hover:underline"
                >
                  {track.artist}
                </Link>
              )}
              {track.album && <span>, {track.album}</span>}
              {track.durationSecs ? <span>, {formatTrackTime(track.durationSecs)}</span> : null}
            </p>
          </div>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-6 sm:px-6">
        {lyrics.isPending ? (
          <SkeletonLines count={7} className="mx-auto max-w-[42ch]" />
        ) : lines.length ? (
          <div className="mx-auto max-w-[42ch] space-y-6">
            {verses(lines).map((verse, index) => (
              <p key={index} className="type-headline leading-[1.6] font-medium text-foreground">
                {verse.map((line, i) => (
                  <span key={i} className="block [text-wrap:pretty]">
                    {line}
                  </span>
                ))}
              </p>
            ))}
          </div>
        ) : (
          <div className="mx-auto max-w-[42ch] py-6 text-center">
            <Quote className="mx-auto size-6 text-ornament" strokeWidth={1.6} />
            <p className="mt-3 type-detail text-muted-foreground">
              No words for this one on LRCLIB, the open lyrics database delune asks. Songs get added all the time, so
              it's worth another look later.
            </p>
          </div>
        )}
      </div>

      {lines.length > 0 && (
        <div className="flex shrink-0 items-center gap-3 border-t px-5 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] sm:px-6">
          <p className="min-w-0 flex-1 type-footnote text-muted-foreground">
            Words from{" "}
            <a
              href="https://lrclib.net"
              target="_blank"
              rel="noreferrer"
              className="underline-offset-4 hover:text-foreground hover:underline"
            >
              LRCLIB
            </a>
            {lyrics.data?.synced ? ", timed to the song" : ""}
          </p>
          <Button variant="ghost" size="sm" onClick={copy}>
            {copied ? <CircleCheck /> : <Copy />} {copied ? "Copied" : "Copy"}
          </Button>
        </div>
      )}
    </>
  )
}
