import { Cover } from "@/components/cover"
import { useMusicViews } from "@/components/music-views"
import { SectionHeader } from "@/components/section-header"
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
  return (
    <section>
      <SectionHeader
        title={shelf.title}
        to={`/shelf/${encodeURIComponent(shelf.id)}`}
        search={{ title: shelf.title }}
      />
      <ul className="-mx-page flex snap-x scroll-px-page gap-4 overflow-x-auto px-page pb-2 [scrollbar-width:thin]">
        {shelf.items.map((item) => (
          <li key={item.id} className="w-[152px] shrink-0 snap-start">
            <ShelfCard item={item} />
          </li>
        ))}
      </ul>
    </section>
  )
}

/**
 * Cover, title, artist and nothing else, like a Doppler shelf: the album opens on a tap, and
 * Get best copy or Play waits there, so a shelf isn't a wall of equal buttons.
 */
export function ShelfCard({ item, className }: { item: ShelfItem; className?: string }) {
  const views = useMusicViews()
  return (
    <button
      type="button"
      onClick={() => views.openAlbum({ artist: item.artist, title: item.album })}
      className={cn(
        "group w-full rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring",
        "animate-in fade-in slide-in-from-bottom-2 duration-500",
        className,
      )}
    >
      <Cover
        src={item.cover ?? undefined}
        alt=""
        status={item.library_album ? { kind: "in-library" } : undefined}
        className="aspect-square w-full rounded-xl shadow-md transition-transform duration-300 group-hover:scale-[1.03]"
      />
      <span className="mt-2 block truncate type-detail font-medium">{item.album}</span>
      <span className="block truncate type-footnote text-muted-foreground">
        {item.by ?? item.artist}
      </span>
    </button>
  )
}
