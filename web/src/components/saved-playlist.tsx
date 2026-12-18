import { Link } from "@tanstack/react-router"
import {
  ArrowDownToLine,
  CircleAlert,
  CircleMinus,
  CirclePlus,
  ExternalLink,
  Gem,
  Inbox,
  LoaderCircle,
} from "lucide-react"
import { useState } from "react"

import { Cover } from "@/components/cover"
import { OptionRow } from "@/components/hunts-section"
import { Button } from "@/components/ui/button"
import { errorText } from "@/lib/api"
import { formatTrackTime } from "@/lib/format"
import { useHunts } from "@/lib/hunts"
import {
  type MissingGroup,
  type MissingState,
  type SavedAlbum,
  type SavedPlaylist,
  type SavedSong,
  GROUP_OF,
  getsAll,
  songState,
  useGetMissing,
  useMayGet,
} from "@/lib/playlists"
import { cn } from "@/lib/utils"

/** Up to four covers as a 2x2 square; fewer than four shows the first whole. */
export function Mosaic({ covers, className }: { covers: (string | null)[]; className?: string }) {
  const art = covers.filter((c): c is string => !!c)
  if (art.length < 4) return <Cover src={art[0]} alt="" className={cn("rounded-xl", className)} />
  return (
    <span className={cn("grid shrink-0 grid-cols-2 grid-rows-2 overflow-hidden rounded-xl bg-muted", className)}>
      {art.slice(0, 4).map((src, i) => (
        <Cover key={i} src={src} alt="" className="size-full" />
      ))}
    </span>
  )
}

/** Small marks for a song the library lacks, by where its album has got to. */
export function StateIcon({ state, progress, className }: { state: MissingState; progress?: number | null; className?: string }) {
  const base = cn("size-4 shrink-0", className)
  switch (GROUP_OF[state]) {
    case "available":
      return <CirclePlus aria-label="Available" className={cn(base, "text-q-lossless")} />
    case "on-the-way":
      if (state === "review") return <Inbox aria-label="In Review" className={cn(base, "text-q-lossless")} />
      if (state === "downloading") return <Ring progress={progress ?? 0} className={base} />
      return <LoaderCircle aria-label="Looking for FLAC" className={cn(base, "animate-spin text-muted-foreground")} />
    case "unavailable":
      return state === "not-found" ? (
        <CircleMinus aria-label="Not found" className={cn(base, "text-muted-foreground")} />
      ) : (
        <CircleAlert aria-label={STATE_TEXT[state]} className={cn(base, "text-q-hires")} />
      )
  }
}

function Ring({ progress, className }: { progress: number; className?: string }) {
  return (
    <svg viewBox="0 0 16 16" role="img" aria-label={`${Math.round(progress)}%`} className={cn("-rotate-90", className)}>
      <circle cx="8" cy="8" r="6" fill="none" strokeWidth="2" className="stroke-primary/25" />
      <circle
        cx="8"
        cy="8"
        r="6"
        fill="none"
        strokeWidth="2"
        strokeLinecap="round"
        pathLength={100}
        strokeDasharray={`${Math.max(4, Math.min(100, progress))} 100`}
        className="stroke-primary transition-[stroke-dasharray] duration-500"
      />
    </svg>
  )
}

const STATE_TEXT: Record<MissingState, string> = {
  "not-started": "",
  "free-flac": "Free FLAC",
  bandcamp: "Free on Bandcamp",
  looking: "Looking for FLAC",
  downloading: "",
  review: "In Review",
  "no-flac": "No FLAC",
  "no-full-copy": "No full copy",
  "not-found": "Not found",
}

/** The playlist's songs in order: title, artist and length, the ones not in the library dimmed. */
export function TrackList({ playlist, songs = playlist.songs }: { playlist: SavedPlaylist; songs?: SavedSong[] }) {
  return (
    <ol className="space-y-0.5">
      {songs.map((song, i) => {
        const state = songState(playlist, song)
        const album = song.album === null ? null : playlist.albums[song.album]
        return (
          <li key={`${i}-${song.title}`} className="flex items-center gap-4 rounded-xl px-2 py-2">
            <Cover src={album?.cover} alt="" className={cn("size-11 rounded-lg", state && "opacity-40")} />
            <span className={cn("min-w-0 flex-1", state && "opacity-50")}>
              <span className="block truncate text-[15px] font-medium">{song.title}</span>
              {song.artist && <span className="block truncate text-[13.5px] text-muted-foreground">{song.artist}</span>}
            </span>
            {state && <StateIcon state={state} progress={album?.progress} />}
            <span
              className={cn(
                "w-10 shrink-0 text-right text-[13px] text-muted-foreground tabular-nums",
                state && "opacity-50",
              )}
            >
              {formatTrackTime(song.duration_secs)}
            </span>
          </li>
        )
      })}
    </ol>
  )
}

const GROUPS: { id: MissingGroup; title: string }[] = [
  { id: "available", title: "Available" },
  { id: "on-the-way", title: "On the way" },
  { id: "unavailable", title: "Unavailable" },
]

/** What's missing, per album, grouped by what can be done about it. Nothing starts without a tap. */
export function MissingSections({ playlist }: { playlist: SavedPlaylist }) {
  const mayGet = useMayGet(playlist)
  const get = useGetMissing(playlist.id)
  const indexed = playlist.albums.map((album, index) => ({ album, index })).filter(({ album }) => album.state)
  // Songs no album was found for are missing too.
  const loose = playlist.songs.filter((s) => s.album === null && !s.in_library)
  const getAll = mayGet && indexed.some(({ album }) => getsAll(album))

  return (
    <div className="space-y-8">
      {GROUPS.map((group) => {
        const rows = indexed.filter(({ album }) => album.state && GROUP_OF[album.state] === group.id)
        const extra = group.id === "unavailable" ? loose : []
        if (!rows.length && !extra.length) return null
        return (
          <section key={group.id}>
            <div className="flex h-9 items-center justify-between gap-4 px-2">
              <h2 className="text-[17px] font-semibold">{group.title}</h2>
              {group.id === "available" && getAll && (
                <Button size="sm" variant="ghost" className="text-primary" disabled={get.isPending} onClick={() => get.mutate([])}>
                  {get.isPending && get.variables?.length === 0 && <LoaderCircle className="animate-spin" />}
                  Get all
                </Button>
              )}
            </div>
            {group.id === "available" && get.isError && (
              <p className="px-2 text-[13.5px] text-destructive">{errorText(get.error)}</p>
            )}
            <ul className="mt-1 space-y-0.5">
              {rows.map(({ album, index }) => (
                <MissingAlbumRow
                  key={index}
                  album={album}
                  mayGet={mayGet}
                  getting={get.isPending && !!get.variables?.includes(index)}
                  onGet={() => get.mutate([index])}
                />
              ))}
              {extra.map((song, i) => (
                <li key={`song-${i}`} className="flex items-center gap-4 rounded-xl px-2 py-2">
                  <Cover src={null} alt="" className="size-14 rounded-xl opacity-60" />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[15.5px] font-semibold">{song.title}</span>
                    {song.artist && (
                      <span className="block truncate text-[13.5px] text-muted-foreground">{song.artist}</span>
                    )}
                    <span className="mt-0.5 block text-[13px] text-muted-foreground">Not found</span>
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )
      })}
    </div>
  )
}

function MissingAlbumRow({
  album,
  mayGet,
  getting,
  onGet,
}: {
  album: SavedAlbum
  mayGet: boolean
  getting: boolean
  onGet: () => void
}) {
  const hunts = useHunts()
  const [picking, setPicking] = useState(false)
  const state = album.state as MissingState
  const hunt = album.hunt_id ? hunts.data?.find((h) => h.id === album.hunt_id) : undefined
  const options = hunt?.options ?? []
  const choosable = mayGet && (state === "no-flac" || state === "no-full-copy") && options.length > 0

  return (
    <li>
      <div className="flex items-center gap-4 rounded-xl px-2 py-2">
        <Cover src={album.cover} alt="" className="size-14 rounded-xl" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[15.5px] font-semibold">{album.album}</span>
          <span className="block truncate text-[13.5px] text-muted-foreground">{album.artist}</span>
          <StateLine album={album} />
        </span>
        {mayGet && getsAll(album) && (
          <Button size="sm" className="rounded-full px-3.5" disabled={getting} onClick={onGet}>
            {getting ? <LoaderCircle className="animate-spin" /> : <ArrowDownToLine />} Get
          </Button>
        )}
        {state === "bandcamp" && album.free_url && (
          <Button
            size="sm"
            variant="outline"
            className="rounded-full px-3.5"
            nativeButton={false}
            render={<a href={album.free_url} target="_blank" rel="noreferrer" />}
          >
            <ExternalLink />
            <span>
              <span className="max-sm:hidden">Open in </span>Bandcamp
            </span>
          </Button>
        )}
        {choosable && (
          <Button
            size="sm"
            variant="outline"
            className="rounded-full px-3.5"
            aria-expanded={picking}
            onClick={() => setPicking((p) => !p)}
          >
            {state === "no-flac" ? "Get anyway" : "Pick"}
          </Button>
        )}
      </div>
      {choosable && picking && hunt && (
        <ul className="mx-2 mt-1 mb-3 divide-y divide-border/60 overflow-hidden rounded-2xl border bg-card/60">
          {options.map((option) => (
            <OptionRow key={option.candidate.id} hunt={hunt} option={option} />
          ))}
        </ul>
      )}
    </li>
  )
}

function StateLine({ album }: { album: SavedAlbum }) {
  const state = album.state
  if (!state || state === "not-started") return null
  const tone =
    state === "free-flac" || state === "bandcamp" || state === "review"
      ? "text-q-lossless"
      : state === "no-flac" || state === "no-full-copy"
        ? "text-q-hires"
        : "text-muted-foreground"
  const body = (
    <>
      {state === "looking" && <LoaderCircle className="size-3.5 animate-spin" />}
      {state === "downloading" && <Ring progress={album.progress ?? 0} className="size-3.5" />}
      {state === "free-flac" && <Gem className="size-3.5" />}
      {state === "downloading" ? `${Math.round(album.progress ?? 0)}%` : STATE_TEXT[state]}
    </>
  )
  const line = cn("mt-0.5 flex items-center gap-1.5 text-[13px] whitespace-nowrap tabular-nums", tone)
  if (state === "review") {
    return (
      <Link to="/review" className={cn(line, "w-fit underline-offset-4 hover:underline")}>
        {body}
      </Link>
    )
  }
  return <span className={line}>{body}</span>
}

/** A just-saved playlist where the import was: what's missing first, then what the library has. */
export function SavedPlaylistBody({ playlist }: { playlist: SavedPlaylist }) {
  const owned = playlist.songs.filter((s) => s.in_library)
  return (
    <div className="space-y-8">
      <MissingSections playlist={playlist} />
      {owned.length > 0 && (
        <section>
          <h2 className="flex h-9 items-center px-2 text-[17px] font-semibold">In your library</h2>
          <TrackList playlist={playlist} songs={owned} />
        </section>
      )}
    </div>
  )
}
