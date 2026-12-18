import { Link, useNavigate } from "@tanstack/react-router"
import { ChevronLeft, ChevronRight, Copy, ExternalLink, ListMusic, MoreHorizontal, Trash2 } from "lucide-react"
import { useState } from "react"

import { ConfirmStrip } from "@/components/confirm-strip"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { MissingSections, Mosaic, TrackList } from "@/components/saved-playlist"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { PROVIDER_NAMES } from "@/lib/api"
import { plural } from "@/lib/format"
import { type SavedPlaylist, missingList, mosaicOf, useRemovePlaylist, useSavedPlaylist, useSavedPlaylists } from "@/lib/playlists"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { PageFrame } from "@/pages/placeholder-pages"

/** Every playlist you've pasted and saved, newest first. */
export function PlaylistsPage() {
  const playlists = useSavedPlaylists()
  return (
    <PageFrame title="Playlists">
      {playlists.isPending ? (
        <ul className="mt-6 space-y-2">
          {[0, 1, 2].map((i) => (
            <li key={i} className="h-20 animate-pulse rounded-2xl bg-muted/40" />
          ))}
        </ul>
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
        <ul className="mt-4 space-y-0.5">
          {playlists.data.map((p) => (
            <li key={p.id}>
              <Link
                to="/playlists/$id"
                params={{ id: p.id }}
                className="flex items-center gap-4 rounded-2xl px-2 py-2 outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
              >
                <Mosaic covers={p.covers} className="size-16" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[16px] font-semibold">{p.title}</span>
                  <span className="block text-[13.5px] text-muted-foreground">{plural(p.songs, "song")}</span>
                  {p.missing > 0 && (
                    <span className="block text-[13.5px] font-medium text-primary">{p.missing} missing</span>
                  )}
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
      className="-ml-1 inline-flex max-w-full items-center gap-0.5 rounded-md text-[15px] text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
    >
      <ChevronLeft className="size-4 shrink-0" />
      <span className="truncate">{label}</span>
    </Link>
  )
}

function Frame({ children }: { children: React.ReactNode }) {
  return <div className="mx-auto w-full max-w-[900px] px-5 pt-8 pb-16 sm:px-10 sm:pt-12">{children}</div>
}

function Loading() {
  return (
    <Frame>
      <div className="h-36 animate-pulse rounded-2xl bg-muted/40" />
      <ul className="mt-8 space-y-2">
        {[0, 1, 2, 3].map((i) => (
          <li key={i} className="h-14 animate-pulse rounded-xl bg-muted/40" />
        ))}
      </ul>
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
  const [confirming, setConfirming] = useState(false)
  const [fromNavidrome, setFromNavidrome] = useState(false)
  const mine = playlist.owner === me.username

  const copy = () =>
    void navigator.clipboard.writeText(missingList(playlist)).then(
      () => toast("Copied"),
      () => toast("Couldn't copy", "error"),
    )

  return (
    <Frame>
      <Back to="/playlists" label="Playlists" />
      <header className="relative mt-5 flex flex-col items-center gap-5 text-center sm:flex-row sm:items-end sm:text-left">
        <Mosaic covers={mosaicOf(playlist)} className="size-44 shadow-[0_24px_50px_-20px_rgb(0_0_0/0.9)] sm:size-36" />
        <div className="min-w-0 flex-1">
          <h1 className="type-display text-[clamp(1.9rem,4vw,2.75rem)] text-balance break-words">{playlist.title}</h1>
          <p className="mt-1 text-[15px] text-muted-foreground">{facts(playlist, me.username)}</p>
          {playlist.missing > 0 && (
            <Link
              to="/playlists/$id/missing"
              params={{ id: playlist.id }}
              className="mt-1 inline-flex items-center gap-0.5 rounded-md text-[15px] font-medium text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
            >
              {playlist.missing} missing
              <ChevronRight className="size-4" />
            </Link>
          )}
        </div>
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label="More"
            className="flex size-10 shrink-0 items-center justify-center rounded-full bg-muted/60 text-foreground outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring max-sm:absolute max-sm:top-0 max-sm:right-0"
          >
            <MoreHorizontal className="size-5" />
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="end"
            className="w-60 p-1.5 [&_[role=menuitem]]:gap-3 [&_[role=menuitem]]:px-2.5 [&_[role=menuitem]]:py-2 [&_[role=menuitem]]:text-[14px]"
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
                <DropdownMenuItem variant="destructive" onClick={() => setConfirming(true)}>
                  <Trash2 /> Remove
                </DropdownMenuItem>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      </header>

      {confirming && (
        <ConfirmStrip
          className="mt-6 rounded-2xl"
          question={`Remove ${playlist.title}?`}
          action="Remove"
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            remove.mutate({ id: playlist.id, navidrome: fromNavidrome })
            void navigate({ to: "/playlists" })
          }}
        >
          {playlist.navidrome_id && (
            <label className="order-last flex basis-full items-center gap-2 text-[14px]">
              <input
                type="checkbox"
                checked={fromNavidrome}
                onChange={(e) => setFromNavidrome(e.target.checked)}
                className="size-4 accent-[var(--destructive)]"
              />
              Remove from Navidrome too
            </label>
          )}
        </ConfirmStrip>
      )}

      <div className="mt-8">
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
      <div className="mt-3 mb-6 flex items-end justify-between gap-4">
        <h1 className="type-display text-[44px]">Missing</h1>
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
