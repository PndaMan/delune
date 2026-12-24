import { AlbumTile, TileRow, TileRowItem } from "@/components/album-tile"
import { NotForMeButton } from "@/components/not-for-me"
import { SectionHeader } from "@/components/section-header"
import { useDismissed } from "@/lib/not-for-me"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { type Shelf, type ShelfItem, useExplore } from "@/lib/watch"

/** Explore's shelves, strongest first: each title opens a page that keeps going. */
export function ExploreShelves() {
  const me = useMe()
  const explore = useExplore(me.permissions.search || me.permissions.request)
  const shelves = explore.data?.shelves ?? []
  if (!shelves.length) return null
  return (
    <>
      {shelves.map((shelf) => (
        <ShelfRow key={shelf.id} shelf={shelf} />
      ))}
    </>
  )
}

function ShelfRow({ shelf }: { shelf: Shelf }) {
  const dismissed = useDismissed()
  const items = shelf.items.filter((item) => !dismissed.has(item.id))
  if (!items.length) return null
  return (
    <section>
      <SectionHeader
        title={shelf.title}
        to={`/shelf/${encodeURIComponent(shelf.id)}`}
        search={{ title: shelf.title }}
      />
      <TileRow>
        {items.map((item) => (
          <TileRowItem key={item.id}>
            <ShelfCard item={item} />
          </TileRowItem>
        ))}
      </TileRow>
    </section>
  )
}

/**
 * Cover, title, artist and nothing else, like a Doppler shelf: the album opens on a tap, and
 * Get best copy or Play waits there, so a shelf isn't a wall of equal buttons. One the library
 * doesn't have gets Not for me on its cover (iOS: owned albums have none).
 */
export function ShelfCard({ item, className }: { item: ShelfItem; className?: string }) {
  return (
    <div className={cn("group/card relative animate-in fade-in slide-in-from-bottom-2 duration-500", className)}>
      <AlbumTile
        artist={item.artist}
        title={item.album}
        cover={item.cover}
        detail={item.by ?? item.artist}
        status={item.library_album ? { kind: "in-library" } : undefined}
      />
      {!item.library_album && <NotForMeButton item={item} look="card" />}
    </div>
  )
}
