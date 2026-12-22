import { Link, useNavigate } from "@tanstack/react-router"
import { ChevronLeft, ChevronRight, Copy, ExternalLink, ListMusic, MoreHorizontal, Trash2 } from "lucide-react"
import { useState } from "react"

import { ConfirmStrip } from "@/components/confirm-strip"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { MissingSections, Mosaic, TrackList } from "@/components/saved-playlist"
import { Button } from "@/components/ui/button"
import { Skeleton, SkeletonRows } from "@/components/ui/skeleton"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { PROVIDER_NAMES } from "@/lib/api"
import { plural } from "@/lib/format"
import {
  type SavedPlaylist,
  missingList,
  mosaicOf,
  useRemovePlaylist,
  useSavedPlaylist,
  useSavedPlaylists,
  useUndoableRemovePlaylist,
} from "@/lib/playlists"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { PageFrame } from "@/pages/placeholder-pages"

/** Every playlist you've pasted and saved, newest first. */
export function PlaylistsPage() {
  const playlists = useSavedPlaylists()
  return (
    <PageFrame title="Playlists">
      {playlists.isPending ? (
        <SkeletonRows art="large" count={4} className="mt-4" />
      ) : playlists.isError ? (
        <ErrorState error={playlists.error} retry={() => void playlists.refetch()} />
      ) : playlists.data.length === 0 ? (
        <EmptyState
          illumination={0.1}
          title="No playlists yet"
          action={
            <Button nativeButton={false} render={<Link to="/" search={{}} />}>
              Paste a playlist link
            </Button>
          }
        />
      ) : (
        <ul className="-mx-2 mt-4">
          {playlists.data.map((p) => (
            <li key={p.id}>
              <Link
                to="/playlists/$id"
                params={{ id: p.id }}
                className="flex items-center gap-inline rounded-2xl px-2 py-2 outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
              >
                <Mosaic covers={p.covers} className="size-14" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate type-row-title font-medium">{p.title}</span>
                  <span className="block truncate type-detail text-muted-foreground">
                    {plural(p.songs, "song")}
                    {p.missing > 0 && <span className="text-warning">, {p.missing} missing</span>}
                  </span>
                </span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </PageFrame>
  )
}

function Back({ to, params, label }: { to: "/playlists" | "/playlists/$id"; params?: { id: string }; label: string }) {
  return (
    <Link
      to={to}
      params={params as never}
      className="-ml-1 inline-flex max-w-full items-center gap-0.5 rounded-md type-body text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
    >
      <ChevronLeft className="size-4 shrink-0" />
      <span className="truncate">{label}</span>
    </Link>
  )
}

function Frame({ children }: { children: React.ReactNode }) {
  return <div className="mx-auto w-full max-w-[900px] px-page pt-8 pb-16 sm:px-10 sm:pt-12">{children}</div>
}

function Loading() {
  return (
    <Frame>
      <Skeleton className="h-4 w-24" />
      <div className="mt-group flex flex-col items-center gap-group sm:flex-row sm:items-end" role="status" aria-label="Loading">
        <Skeleton className="size-44 rounded-2xl sm:size-36" />
        <div className="w-full flex-1 space-y-2 max-sm:flex max-sm:flex-col max-sm:items-center">
          <Skeleton className="h-9 w-2/3" />
          <Skeleton className="h-4 w-1/3 bg-muted/50" />
        </div>
      </div>
      <SkeletonRows count={6} className="mt-group" />
    </Frame>
  )
}

/** "Spotify playlist, 42 songs", and whose it is when it isn't yours. */
function facts(playlist: SavedPlaylist, me: string): string {
  return [
    playlist.provider ? `${PROVIDER_NAMES[playlist.provider]} playlist` : "Playlist",
    plural(playlist.songs.length, "song"),
    playlist.owner !== me && `for ${playlist.owner}`,
  ]
    .filter(Boolean)
    .join(", ")
}

/** A saved playlist: its songs in order, the ones the library lacks dimmed. */
export function PlaylistPage({ id }: { id: string }) {
  const playlist = useSavedPlaylist(id)
  if (playlist.isPending) return <Loading />
  if (playlist.isError) {
    return (
      <Frame>
        <Back to="/playlists" label="Playlists" />
        <ErrorState error={playlist.error} retry={() => void playlist.refetch()} />
      </Frame>
    )
  }
  return <PlaylistView playlist={playlist.data} />
}

function PlaylistView({ playlist }: { playlist: SavedPlaylist }) {
  const me = useMe()
  const navigate = useNavigate()
  const remove = useRemovePlaylist()
  const removeHere = useUndoableRemovePlaylist()
  // Only taking it out of Navidrome too asks first: Undo can't bring Navidrome's copy back.
  const [confirming, setConfirming] = useState(false)
  const mine = playlist.owner === me.username

  const copy = () =>
    void navigator.clipboard.writeText(missingList(playlist)).then(
      () => toast("Copied"),
      () => toast("Couldn't copy", "error"),
    )

  return (
    <Frame>
      <Back to="/playlists" label="Playlists" />
      <header className="relative mt-group flex flex-col items-center gap-group text-center sm:flex-row sm:items-end sm:text-left">
        <Mosaic covers={mosaicOf(playlist)} className="size-44 shadow-[0_24px_50px_-20px_rgb(0_0_0/0.9)] sm:size-36" />
        <div className="min-w-0 flex-1">
          <h1 className="type-display text-balance break-words">{playlist.title}</h1>
          <p className="mt-1 type-body text-muted-foreground">{facts(playlist, me.username)}</p>
          {playlist.missing > 0 && (
            <Link
              to="/playlists/$id/missing"
              params={{ id: playlist.id }}
              className="mt-1 inline-flex items-center gap-0.5 rounded-md type-body font-medium text-warning outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
            >
              {playlist.missing} missing
              <ChevronRight className="size-4" />
            </Link>
          )}
        </div>
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label="More"
            className="flex size-11 shrink-0 items-center justify-center rounded-full bg-muted/60 text-foreground outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring max-sm:absolute max-sm:top-0 max-sm:right-0"
          >
            <MoreHorizontal className="size-5" />
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="end"
            className="w-60 p-2 [&_[role=menuitem]]:gap-3 [&_[role=menuitem]]:px-3 [&_[role=menuitem]]:py-2 [&_[role=menuitem]]:type-detail"
          >
            {playlist.navidrome_link && (
              <DropdownMenuItem onClick={() => window.open(playlist.navidrome_link ?? "", "_blank", "noreferrer")}>
                <ExternalLink /> Open in Navidrome
              </DropdownMenuItem>
            )}
            <DropdownMenuItem
              disabled={!playlist.missing}
              onClick={() => void navigate({ to: "/playlists/$id/missing", params: { id: playlist.id } })}
            >
              <ListMusic /> Missing
              <span className="ml-auto text-muted-foreground tabular-nums">{playlist.missing}</span>
            </DropdownMenuItem>
            <DropdownMenuItem disabled={!playlist.missing} onClick={copy}>
              <Copy /> Copy missing list
            </DropdownMenuItem>
            {mine && (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  variant="destructive"
                  onClick={() => {
                    void navigate({ to: "/playlists" })
                    removeHere(playlist.id)
                  }}
                >
                  <Trash2 /> Remove
                </DropdownMenuItem>
                {playlist.navidrome_id && (
                  <DropdownMenuItem variant="destructive" onClick={() => setConfirming(true)}>
                    <Trash2 /> Remove from Navidrome too
                  </DropdownMenuItem>
                )}
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      </header>

      {confirming && (
        <ConfirmStrip
          className="mt-6 rounded-2xl"
          question={`Remove ${playlist.title} here and from Navidrome?`}
          action="Remove"
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            remove.mutate({ id: playlist.id, navidrome: true })
            void navigate({ to: "/playlists" })
          }}
        />
      )}

      <div className="mt-group">
        <TrackList playlist={playlist} />
      </div>
    </Frame>
  )
}

/** What a playlist is missing, per album, with what can be done about each. */
export function PlaylistMissingPage({ id }: { id: string }) {
  const playlist = useSavedPlaylist(id)
  if (playlist.isPending) return <Loading />
  if (playlist.isError) {
    return (
      <Frame>
        <Back to="/playlists" label="Playlists" />
        <ErrorState error={playlist.error} retry={() => void playlist.refetch()} />
      </Frame>
    )
  }
  const p = playlist.data
  const copy = () =>
    void navigator.clipboard.writeText(missingList(p)).then(
      () => toast("Copied"),
      () => toast("Couldn't copy", "error"),
    )
  return (
    <Frame>
      <Back to="/playlists/$id" params={{ id }} label={p.title} />
      <div className="mt-3 mb-group flex items-end justify-between gap-4">
        <h1 className="type-display">Missing</h1>
        {p.missing > 0 && (
          <Button variant="outline" size="sm" className="mb-2 rounded-full px-3" onClick={copy}>
            <Copy /> Copy list
          </Button>
        )}
      </div>
      {p.missing === 0 ? <EmptyState illumination={1} title="Nothing missing" /> : <MissingSections playlist={p} />}
    </Frame>
  )
}
