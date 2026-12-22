import { Dialog } from "@base-ui/react/dialog"
import { Link, useNavigate, useSearch } from "@tanstack/react-router"
import { ArrowDownToLine, Check, CircleCheck, CircleMinus, Ellipsis, Pause, Play, Search, X } from "lucide-react"
import { useState } from "react"

import { AlbumRowLink } from "@/components/album-row-link"
import { Cover } from "@/components/cover"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { FollowButton } from "@/components/follow-button"
import { SoundcloudGlyph } from "@/components/soundcloud"
import { FailedStarts, Starting } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { SkeletonRows } from "@/components/ui/skeleton"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { type AlbumFollow, useAlbumFollows, useFollows } from "@/lib/automation"
import { plural } from "@/lib/format"
import { isStarting } from "@/lib/optimistic"
import { type AlbumHit, type ArtistHit, useMusicSearch } from "@/lib/music"
import { type SoundcloudFollow, useSetSoundcloudFollow, useSoundcloudFollows } from "@/lib/soundcloud"
import {
  MIN_QUALITY_LABELS,
  type MinQuality,
  type WishlistItem,
  useAddToWishlist,
  useRemoveFromWishlist,
  useUpdateWishlist,
  useWishlist,
} from "@/lib/wishlist"
import { canRemove } from "@/lib/roles"
import { useMe } from "@/lib/session"
import { orderWishes, wishDisplay, wishStatus } from "@/lib/wishlist-display"
import { useDebounced } from "@/lib/use-debounced"
import { cn } from "@/lib/utils"

const QUALITIES = Object.keys(MIN_QUALITY_LABELS) as MinQuality[]

/** "Looking soon" after a comma reads "Burial, looking soon". */
const lowerFirst = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

/**
 * The wishlist over whichever page `?wishlist` is on: one sheet for the whole app, from
 * Search's bookmark, Downloads' ⋯ or a link. Closing it leaves the page as it was.
 */
export function WishlistOverPage() {
  const open = useSearch({ strict: false, select: (search) => !!(search as { wishlist?: boolean }).wishlist })
  const navigate = useNavigate()
  return (
    <WishlistSheet
      open={open}
      onClose={() =>
        void navigate({ to: ".", search: (old: Record<string, unknown>) => ({ ...old, wishlist: undefined }) } as never)
      }
    />
  )
}

/**
 * Everything delune is watching for, in one place: search for an artist or album,
 * add it, and see how the hunt is going. Opened from the search bar.
 */
export function WishlistSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [query, setQuery] = useState("")
  // A pause in typing, not every key, asks Deezer.
  const search = useMusicSearch(useDebounced(query, 150))
  const wishlist = useWishlist()
  const follows = useFollows()
  const albumFollows = useAlbumFollows()
  const soundcloud = useSoundcloudFollows()
  const items = orderWishes(wishlist.data ?? [])
  const typing = query.trim().length >= 2
  const lists = [wishlist, follows, albumFollows, soundcloud]
  const empty = !items.length && !follows.data?.length && !albumFollows.data?.length && !soundcloud.data?.length
  // The list itself failing is an error; a follow list failing alone just leaves its group out.

  return (
    <Dialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-scrim backdrop-blur-md transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <Dialog.Popup className="fixed inset-x-0 bottom-0 z-50 flex h-[92dvh] flex-col overflow-hidden rounded-t-3xl border-t bg-card outline-none transition-transform duration-200 data-ending-style:translate-y-full data-starting-style:translate-y-full sm:inset-0 sm:m-auto sm:h-[min(88dvh,820px)] sm:w-[min(94vw,680px)] sm:rounded-3xl sm:border sm:shadow-[0_40px_120px_-20px_rgb(0_0_0/0.8)] sm:data-ending-style:translate-y-0 sm:data-starting-style:translate-y-0">
          <header className="border-b p-5 pb-4 sm:p-6 sm:pb-4">
            {/* A sheet closes at its top left (HIG Sheets), as on the iPhone; Escape and a tap outside too. */}
            <div className="flex items-center gap-2">
              <Dialog.Close
                aria-label="Close"
                className="-ml-2 flex size-9 items-center justify-center rounded-full text-muted-foreground outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
              >
                <X className="size-5" />
              </Dialog.Close>
              <Dialog.Title className="flex-1 type-title">Wishlist</Dialog.Title>
            </div>
            <div className="relative mt-4">
              <Search className="pointer-events-none absolute top-1/2 left-3.5 size-4 -translate-y-1/2 text-muted-foreground" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Artist or album"
                aria-label="Search for an artist or album"
                autoComplete="off"
                className="h-12 w-full rounded-xl border bg-background/60 pr-10 pl-10 type-row-title outline-none focus:border-primary/50"
              />
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery("")}
                  aria-label="Clear"
                  className="absolute top-1/2 right-2 flex size-8 -translate-y-1/2 items-center justify-center rounded-lg text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <X className="size-4" />
                </button>
              )}
            </div>
          </header>

          <div className="scrollbar-themed min-h-0 flex-1 overflow-y-auto px-2 pb-[max(1rem,env(safe-area-inset-bottom))] sm:px-3">
            {typing ? (
              <Results
                search={search.data}
                pending={search.isFetching}
                failed={search.isError}
                query={query}
                onAdded={() => setQuery("")}
              />
            ) : wishlist.isError && !wishlist.data ? (
              <ErrorState error={wishlist.error} retry={() => void wishlist.refetch()} className="py-14" />
            ) : empty && lists.some((list) => list.isPending) ? (
              <SkeletonRows art="large" count={5} className="px-3 pt-group" />
            ) : empty ? (
              <EmptyState illumination={0.15} title="Nothing on the wishlist" className="py-14" />
            ) : (
              <>
                <FailedStarts queryKey={["wishlist"]} className="px-3 pt-2" />
                <Group title="Albums" count={items.length}>
                  {items.map((item) => (
                    <WishRow key={item.id} item={item} />
                  ))}
                </Group>
                <Group title="Artists" count={follows.data?.length ?? 0}>
                  {(follows.data ?? []).map((follow) => (
                    <FollowRow key={follow.deezer_id} follow={follow} />
                  ))}
                </Group>
                <Group title="Kept complete" count={albumFollows.data?.length ?? 0}>
                  {(albumFollows.data ?? []).map((follow) => (
                    <AlbumFollowRow key={`${follow.id}-${follow.added_by}`} follow={follow} />
                  ))}
                </Group>
                <Group title="SoundCloud" count={soundcloud.data?.length ?? 0}>
                  {(soundcloud.data ?? []).map((follow) => (
                    <SoundcloudFollowRow key={follow.id} follow={follow} />
                  ))}
                </Group>
              </>
            )}
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}

function Group({ title, count, children }: { title: string; count: number; children: React.ReactNode }) {
  if (!count) return null
  return (
    <section className="pt-group">
      <h3 className="px-3 pb-1 type-section">{title}</h3>
      <ul>{children}</ul>
    </section>
  )
}

/** What matched what someone typed: artists to follow, albums to watch for. */
function Results({
  search,
  pending,
  failed,
  query,
  onAdded,
}: {
  search: { artists: ArtistHit[]; albums: AlbumHit[] } | undefined
  pending: boolean
  failed: boolean
  query: string
  onAdded: () => void
}) {
  const add = useAddToWishlist()
  const nothing = search && !search.artists.length && !search.albums.length

  return (
    <div className="pb-4">
      {search?.artists.length ? (
        <Group title="Artists" count={search.artists.length}>
          {search.artists.map((artist) => (
            <ArtistResult key={artist.name} artist={artist} />
          ))}
        </Group>
      ) : null}
      {search?.albums.length ? (
        <Group title="Albums" count={search.albums.length}>
          {search.albums.map((album) => (
            <AlbumResult key={`${album.artist}-${album.title}`} album={album} onAdded={onAdded} />
          ))}
        </Group>
      ) : null}
      {pending && !search && <SkeletonRows count={4} className="px-3 pt-group" />}
      {failed && !search && (
        <div className="px-4 py-8 text-center">
          <p className="type-row-title text-muted-foreground">Search is down</p>
          <Button
            variant="outline"
            className="mt-3"
            onClick={() => {
              add.mutate({ query: query.trim() })
              onAdded()
            }}
          >
            Watch for “{query.trim()}”
          </Button>
        </div>
      )}
      {nothing && !pending && (
        <div className="px-4 py-8 text-center">
          <p className="type-row-title text-muted-foreground">Nothing for “{query.trim()}”</p>
          <Button
            variant="outline"
            className="mt-3"
            onClick={() => {
              add.mutate({ query: query.trim() })
              onAdded()
            }}
          >
            Watch for “{query.trim()}” anyway
          </Button>
        </div>
      )}
    </div>
  )
}

function ArtistResult({ artist }: { artist: ArtistHit }) {
  return (
    <li className="flex items-center gap-3 rounded-xl px-3 py-2">
      <Cover src={artist.picture ?? undefined} alt="" className="size-11 rounded-full" />
      <div className="min-w-0 flex-1">
        <p className="truncate type-row-title font-medium">{artist.name}</p>
        <p className="truncate type-detail text-muted-foreground tabular-nums">
          {artist.listeners ? `${artist.listeners.toLocaleString()} followers` : "Artist"}
        </p>
      </div>
      <FollowButton artist={artist.name} size="small" />
    </li>
  )
}

function AlbumResult({ album, onAdded }: { album: AlbumHit; onAdded: () => void }) {
  const add = useAddToWishlist()
  const wishlist = useWishlist()
  const query = `${album.artist} ${album.title}`
  const already = (wishlist.data ?? []).find((item) => item.query.toLowerCase() === query.toLowerCase())
  return (
    <li className="flex items-center gap-3 rounded-xl px-3 py-2">
      <AlbumRowLink artist={album.artist} title={album.title}>
        <Cover src={album.cover ?? undefined} alt="" className="cover-small" />
        <span className="min-w-0 flex-1">
          <span className="block truncate type-row-title font-medium">{album.title}</span>
          <span className="block truncate type-detail text-muted-foreground">
            {album.artist}
            {album.track_count ? `, ${plural(album.track_count, "track")}` : ""}
          </span>
        </span>
      </AlbumRowLink>
      {already && isStarting(already) ? (
        <Starting className="pr-2">On the list</Starting>
      ) : already ? (
        <span className="flex shrink-0 items-center gap-2 pr-2 type-detail text-q-lossless">
          <Check className="size-4" /> On the list
        </span>
      ) : (
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            add.mutate({ query, cover: album.cover, artist: album.artist, album: album.title })
            onAdded()
          }}
        >
          Watch for it
        </Button>
      )}
    </li>
  )
}

/** Cover first, the album over its artist, a word on where it is; everything else under ⋯. */
function WishRow({ item }: { item: WishlistItem }) {
  const me = useMe()
  const update = useUpdateWishlist()
  const remove = useRemoveFromWishlist()
  const best = item.best
  const shown = wishDisplay(item)
  const starting = isStarting(item)
  const under = item.track ? (shown.artist ?? shown.title) : shown.artist

  return (
    <li className="flex items-center gap-inline rounded-xl px-3 py-2 hover:bg-accent/40">
      <AlbumRowLink artist={best?.parent ?? shown.artist} title={best?.title ?? shown.title}>
        <Cover
          src={item.cover ?? undefined}
          alt=""
          className={cn("cover-row transition-[filter]", item.paused && "grayscale")}
        />
        <div className="min-w-0 flex-1">
        <p className={cn("truncate type-row-title font-medium", item.paused && "text-tertiary-foreground")}>{item.track ?? shown.title}</p>
        {/* Two lines, as on Apple Music: the artist, then where the hunt is, in its colour. */}
        {starting ? (
          <Starting className="max-w-full truncate">{under ? `${under}, adding` : "Adding"}</Starting>
        ) : (
          <p className={cn("truncate type-detail", item.paused ? "text-tertiary-foreground" : "text-muted-foreground")}>
            {under && `${under}, `}
            <span className={cn(item.download_id && "text-foreground")}>
              {under ? lowerFirst(wishStatus(item)) : wishStatus(item)}
            </span>
          </p>
        )}
        </div>
      </AlbumRowLink>
      {item.download_id && (
        <Button
          variant="ghost"
          size="icon"
          nativeButton={false}
          render={<Link to="/downloads" />}
          aria-label="See the download"
        >
          <ArrowDownToLine />
        </Button>
      )}
      {!starting && (
        <DropdownMenu>
          <DropdownMenuTrigger
            aria-label={`More for ${item.query}`}
            render={<Button variant="ghost" size="icon" className="text-muted-foreground" />}
          >
            <Ellipsis />
          </DropdownMenuTrigger>
          {/* The app's menu order: the row's actions, then choices, then removal last. */}
          <DropdownMenuContent align="end" className="min-w-44">
            {!item.download_id && (
              <>
                <DropdownMenuItem onClick={() => update.mutate({ id: item.id, paused: !item.paused })}>
                  {item.paused ? <Play /> : <Pause />} {item.paused ? "Resume" : "Pause"}
                </DropdownMenuItem>
                <DropdownMenuSeparator />
              </>
            )}
            <DropdownMenuRadioGroup
              value={item.min_quality}
              onValueChange={(min_quality: MinQuality) => update.mutate({ id: item.id, min_quality })}
            >
              {QUALITIES.map((quality) => (
                <DropdownMenuRadioItem key={quality} value={quality}>
                  {MIN_QUALITY_LABELS[quality]}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
            {canRemove(me, item.added_by) && (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuItem variant="destructive" onClick={() => remove(item.id)}>
                  <CircleMinus /> Remove
                </DropdownMenuItem>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </li>
  )
}

function FollowRow({ follow }: { follow: { artist: string; picture: string | null; deezer_id: number; seen: number[] } }) {
  return (
    <li className="flex items-center gap-3 rounded-xl px-3 py-2 hover:bg-accent/40">
      <Cover src={follow.picture ?? undefined} alt="" className="size-14 rounded-full" />
      <Link
        to="/artist/$name"
        params={{ name: follow.artist }}
        className="min-w-0 flex-1 outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <p className="truncate type-row-title font-medium underline-offset-4 hover:underline">{follow.artist}</p>
        <p className="type-detail text-muted-foreground tabular-nums">
          {follow.seen.length ? plural(follow.seen.length, "release") : "Watching"}
        </p>
      </Link>
      <FollowButton artist={follow.artist} size="small" />
    </li>
  )
}

function AlbumFollowRow({ follow }: { follow: AlbumFollow }) {
  const asked = follow.queued.filter((q) => q !== "*album*").length
  const status = follow.queued.includes("*album*")
    ? "Whole album wanted"
    : asked
      ? `${plural(asked, "track")} wanted`
      : follow.last_checked
        ? "Complete"
        : "Checking"
  return (
    <li className="flex items-center gap-3 rounded-xl px-3 py-2 hover:bg-accent/40">
      <AlbumRowLink artist={follow.artist} title={follow.title}>
        <Cover src={follow.cover ?? undefined} alt="" className="cover-row" />
        <span className="min-w-0 flex-1">
          <span className="block truncate type-row-title font-medium">{follow.title}</span>
          <span className="block truncate type-detail text-muted-foreground">
            {follow.artist}, {status.toLowerCase()}
          </span>
        </span>
      </AlbumRowLink>
      <FollowButton artist={follow.artist} album={follow.title} size="small" />
    </li>
  )
}

function SoundcloudFollowRow({ follow }: { follow: SoundcloudFollow }) {
  const unfollow = useSetSoundcloudFollow()
  return (
    <li className="flex items-center gap-3 rounded-xl px-3 py-2 hover:bg-accent/40">
      <Cover src={follow.avatar ?? undefined} alt="" className="size-14 rounded-full" />
      <Link
        to="/artist/$name"
        params={{ name: follow.name }}
        className="min-w-0 flex-1 outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <p className="flex items-center gap-2 truncate type-row-title font-medium underline-offset-4 hover:underline">
          {follow.name} <SoundcloudGlyph className="size-3.5 shrink-0 text-brand-soundcloud" />
        </p>
      </Link>
      <Button
        variant="ghost"
        size="sm"
        onClick={() => unfollow.mutate({ artist: String(follow.id), on: false })}
        disabled={unfollow.isPending}
        className="text-muted-foreground"
      >
        <CircleCheck /> Following
      </Button>
    </li>
  )
}
