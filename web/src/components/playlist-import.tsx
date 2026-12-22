import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { Check, ChevronDown, Gem, LoaderCircle } from "lucide-react"
import { useMemo, useState } from "react"

import { Cover } from "@/components/cover"
import { CatalogueMark } from "@/components/source-marks"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { SavedPlaylistBody } from "@/components/saved-playlist"
import { FailedLine, Starting } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { errorText, type ResolvedLink } from "@/lib/api"
import type { Hunt } from "@/lib/api.generated"
import { plural } from "@/lib/format"
import { type HuntBatch, type PlaylistAlbum, huntLabel, huntRequest, useNavidromePlaylist, usePlaylistAlbums } from "@/lib/hunts"
import { useStartHunts } from "@/lib/hunt-starts"
import { huntFor, useShownHunts } from "@/lib/hunt-view"
import { isStarting, reasonOf } from "@/lib/optimistic"
import { useSavePlaylist, useSavedPlaylist } from "@/lib/playlists"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"

/** The server takes this many albums per request. */
const BATCH = 200

const keyOf = (album: PlaylistAlbum) => album.deezer_id?.toString() ?? `${album.artist}\n${album.album}`.toLowerCase()

/**
 * A pasted playlist, as the albums its songs are on. delune gets the best complete
 * copy of each, the same way as "Get best copy" on one album. Getting them saves the
 * playlist too, and the screen turns into it: what's missing first, live.
 */
export function PlaylistImport({ link, url }: { link: ResolvedLink; url: string }) {
  const me = useMe()
  const albums = usePlaylistAlbums(url)
  // Every album shows as looking the moment Get is tapped; the batches go in the background.
  const start = useStartHunts()
  const hunts = useShownHunts()
  const [skipped, setSkipped] = useState<Set<string>>(new Set())
  const mirror = useNavidromePlaylist()
  const save = useSavePlaylist()
  const client = useQueryClient()
  const navigate = useNavigate()
  const [savedId, setSavedId] = useState<string | null>(null)
  const saved = useSavedPlaylist(savedId)
  // Asked after every "Get all", unless they've chosen to always have it done.
  const [asking, setAsking] = useState(false)

  const wanted = useMemo(
    () => (albums.data?.albums ?? []).filter((a) => !a.in_library && !skipped.has(keyOf(a))),
    [albums.data, skipped],
  )
  const getAll = useMutation({
    meta: { quiet: true },
    mutationFn: async () => {
      // Albums the library already has whole never leave the page; count them in.
      const owned = (albums.data?.albums ?? []).filter((a) => a.in_library).length
      const total: HuntBatch = { started: 0, already: 0, in_library: owned }
      for (let i = 0; i < wanted.length; i += BATCH) {
        const batch = await start.mutateAsync(
          wanted.slice(i, i + BATCH).map((a) =>
            huntRequest({
              artist: a.artist,
              album: a.album,
              year: a.year,
              cover: a.cover,
              deezer_id: a.deezer_id,
              playlist: albums.data?.title ?? link.title,
            }),
          ),
        )
        total.started += batch.started
        total.already += batch.already
        total.in_library += batch.in_library
      }
      // Every album goes in, ticked or not, so what wasn't got now shows as missing.
      const playlist = await save.mutateAsync({ url, albums: albums.data?.albums ?? [] })
      return { total, playlist }
    },
    onSuccess: ({ playlist }) => {
      setSavedId(playlist.id)
      toast("Saved to Playlists", "info", {
        label: "Open",
        run: () => void navigate({ to: "/playlists/$id", params: { id: playlist.id } }),
      })
      if (me.preferences.auto_playlists) makePlaylist()
      else setAsking(true)
    },
  })
  // The saved playlist learns its Navidrome playlist once that's made.
  const makePlaylist = () =>
    mirror.mutate(url, { onSettled: () => void client.invalidateQueries({ queryKey: ["playlists"] }) })

  if (albums.isPending) {
    return (
      <div className="mt-group pb-24">
        <ul className="space-y-2">
          {[0, 1, 2, 3].map((i) => (
            <li key={i} className="h-18 animate-pulse rounded-2xl bg-muted/40" />
          ))}
        </ul>
      </div>
    )
  }
  if (albums.isError) {
    return <ErrorState error={albums.error} retry={() => void albums.refetch()} />
  }
  const list = albums.data.albums
  if (!list.length) {
    return <EmptyState illumination={0.1} title="No albums found" />
  }
  const canGet = me.permissions.search && me.permissions.download

  if (saved.data) {
    return (
      <div className="mt-group pb-30">
        {(asking || mirror.isPending || mirror.data || mirror.isError) && (
          <div className="mb-group flex min-h-12 flex-wrap items-center justify-end gap-3 border-b pb-3">
            {asking ? (
              <>
                <span className="min-w-0 flex-1 text-[15px] font-medium">Make it a Navidrome playlist?</span>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => {
                    setAsking(false)
                    makePlaylist()
                  }}
                >
                  Yes
                </Button>
                <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
                  No
                </Button>
              </>
            ) : (
              <p className="flex min-w-0 flex-1 items-center gap-2 text-[15px]">
                {mirror.isPending && <LoaderCircle className="size-4 shrink-0 animate-spin text-muted-foreground" />}
                {mirror.data && (
                  <>
                    <Check className="size-4 shrink-0 text-q-lossless" />
                    Navidrome playlist made
                  </>
                )}
                {mirror.isError && <span className="text-destructive">{errorText(mirror.error)}</span>}
              </p>
            )}
          </div>
        )}
        <SavedPlaylistBody playlist={saved.data} />
      </div>
    )
  }

  return (
    <div className="mt-group pb-30">
      <ul>
        {list.map((album) => {
          const key = keyOf(album)
          const on = !album.in_library && !skipped.has(key)
          return (
            <li key={key}>
              <AlbumRow
                album={album}
                on={on}
                hunt={album.in_library ? undefined : huntFor(hunts, album.artist, album.album)}
                onToggle={
                  album.in_library || !canGet
                    ? undefined
                    : () =>
                        setSkipped((current) => {
                          const next = new Set(current)
                          if (next.has(key)) next.delete(key)
                          else next.add(key)
                          return next
                        })
                }
              />
            </li>
          )
        })}
      </ul>

      {albums.data.unmatched.length > 0 && <Unmatched songs={albums.data.unmatched.map((s) => s.title)} />}

      {canGet && (
        <div
          className={cn(
            "sticky bottom-[calc(var(--chrome-bottom,0px)+var(--player-height,0px)+1rem)] mt-6 flex flex-wrap items-center justify-end gap-3",
            // Only a bar once there's something to say; before that, just the button.
            (getAll.isError || getAll.isPending) && "rounded-2xl border bg-card/90 px-4 py-3 backdrop-blur-md",
          )}
        >
          {getAll.isPending ? (
            <Starting>{wanted.length ? plural(wanted.length, "album") : null}</Starting>
          ) : (
            <>
              {getAll.isError && (
                <FailedLine className="flex-1" reason={reasonOf(getAll.error)}
                  onRetry={() => getAll.mutate()}
                  onDismiss={() => getAll.reset()}
                />
              )}
              {!getAll.isError && (
                <Button size="lg" className="h-11 rounded-xl px-5 font-semibold shadow-lg" onClick={() => getAll.mutate()}>
                  <Gem />
                  {wanted.length ? `Get ${plural(wanted.length, "album")}` : "Save playlist"}
                </Button>
              )}
            </>
          )}
        </div>
      )}
    </div>
  )
}

function AlbumRow({
  album,
  on,
  hunt,
  onToggle,
}: {
  album: PlaylistAlbum
  on: boolean
  /** The hunt getting it, once Get is tapped: shown in place of the tick. */
  hunt?: Hunt
  onToggle?: () => void
}) {
  const body = (
    <>
      <span className="relative shrink-0">
        <Cover src={album.cover} alt="" className={cn("size-14 rounded-xl", album.in_library && "grayscale")} />
        {album.deezer_id !== null && <CatalogueMark className="right-1 bottom-1 scale-90" />}
      </span>
      <span className="min-w-0 flex-1">
        <span className={cn("block truncate text-[15.5px] font-semibold", album.in_library && "text-tertiary-foreground")}>
          {album.album}
        </span>
        <span className="block truncate text-[13.5px] text-muted-foreground">
          {album.artist}
          {album.year ? <span className="text-tertiary-foreground"> {album.year}</span> : null}
        </span>
        <span className="mt-0.5 block truncate text-[13px] text-muted-foreground">{album.songs.join(", ")}</span>
      </span>
      {album.in_library ? (
        <span className="shrink-0 text-[13px] text-q-lossless">In your library</span>
      ) : album.owned_tracks > 0 && album.track_count ? (
        <span className="shrink-0 text-[13px] text-muted-foreground tabular-nums">
          {album.owned_tracks}/{album.track_count}
        </span>
      ) : null}
      {hunt ? (
        <span
          className={cn(
            "flex shrink-0 items-center gap-2 text-[13px] text-muted-foreground",
            isStarting(hunt) && "animate-pulse motion-reduce:animate-none",
          )}
        >
          <LoaderCircle className="size-3.5 animate-spin motion-reduce:animate-none" />
          {huntLabel(hunt)}
        </span>
      ) : !album.in_library && (
        onToggle && (
          <span
            aria-hidden
            className={cn(
              "flex size-6 shrink-0 items-center justify-center rounded-full border transition-colors",
              on ? "border-primary bg-primary text-primary-foreground" : "border-border",
            )}
          >
            {on && <Check className="size-3.5" />}
          </span>
        )
      )}
    </>
  )
  const row = "-mx-2 flex w-[calc(100%+1rem)] items-center gap-inline rounded-2xl px-2 py-2 text-left"
  if (!onToggle || hunt) return <div className={row}>{body}</div>
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={on}
      onClick={onToggle}
      className={cn(row, "outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring")}
    >
      {body}
    </button>
  )
}

function Unmatched({ songs }: { songs: string[] }) {
  const [open, setOpen] = useState(false)
  return (
    <div className="mt-group">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        className="flex items-center gap-2 text-[14px] text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
      >
        {plural(songs.length, "song")} without an album
        <ChevronDown className={cn("size-4 transition-transform", open && "rotate-180")} />
      </button>
      {open && <p className="mt-2 text-[13.5px] text-muted-foreground">{songs.join(", ")}</p>}
    </div>
  )
}
