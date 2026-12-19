import { Play } from "lucide-react"

import { BestCopyButton } from "@/components/best-copy"
import { Cover } from "@/components/cover"
import { useMusicViews } from "@/components/music-views"
import { SectionHeader } from "@/components/section-header"
import { Button } from "@/components/ui/button"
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
      <SectionHeader title={shelf.title} to={`/shelf/${encodeURIComponent(shelf.id)}`} />
      <ul className="-mx-5 flex snap-x scroll-px-5 gap-4 overflow-x-auto px-5 pb-2 [scrollbar-width:thin]">
        {shelf.items.map((item) => (
          <li key={item.id} className="w-[152px] shrink-0 snap-start">
            <ShelfCard item={item} />
          </li>
        ))}
      </ul>
    </section>
  )
}

/** Cover first; Play in Navidrome when the library has it, Get best copy when it doesn't. */
export function ShelfCard({ item, className }: { item: ShelfItem; className?: string }) {
  const views = useMusicViews()
  return (
    <div className={cn("animate-in fade-in slide-in-from-bottom-2 duration-500", className)}>
      <button
        type="button"
        onClick={() => views.openAlbum({ artist: item.artist, title: item.album })}
        className="group w-full rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <Cover
          src={item.cover ?? undefined}
          alt=""
          className="aspect-square w-full rounded-xl shadow-md transition-transform duration-300 group-hover:scale-[1.03]"
        />
        <span className="mt-2 block truncate text-[14px] font-medium">{item.album}</span>
        <span className={cn("block truncate text-[12.5px]", item.by ? "text-primary" : "text-muted-foreground")}>
          {item.by ?? item.artist}
        </span>
      </button>
      {item.library_album ? (
        item.navidrome_link && (
          <Button
            variant="outline"
            size="sm"
            className="mt-2 w-full"
            nativeButton={false}
            render={<a href={item.navidrome_link} target="_blank" rel="noopener noreferrer" />}
          >
            <Play /> Play
          </Button>
        )
      ) : (
        <BestCopyButton
          album={{ artist: item.artist, album: item.album, deezer_id: item.deezer_album, cover: item.cover }}
          className="mt-2 w-full"
        />
      )}
    </div>
  )
}
