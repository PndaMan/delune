import { useParams, useSearch } from "@tanstack/react-router"
import { RotateCw } from "lucide-react"
import { useEffect, useRef } from "react"

import { TileGrid } from "@/components/album-tile"
import { BackLink } from "@/components/back-link"
import { ShelfCard } from "@/components/explore-shelves"
import { ErrorState } from "@/components/empty-state"
import { Button } from "@/components/ui/button"
import { Skeleton, SkeletonTiles } from "@/components/ui/skeleton"
import { useDismissed } from "@/lib/not-for-me"
import { useExplore, useShelfPages } from "@/lib/watch"

/** A whole shelf, page after page: the next one is asked for well before the end shows. */
export function ShelfPage() {
  const { id } = useParams({ from: "/shelf/$id" })
  // The row that opened it names it, so the title shows before the shelf loads.
  const named = useSearch({ from: "/shelf/$id" }).title
  const explore = useExplore()
  const preview = explore.data?.shelves?.find((s) => s.id === id)
  const pages = useShelfPages(id)
  const dismissed = useDismissed()
  const end = useRef<HTMLDivElement>(null)
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = pages

  useEffect(() => {
    const node = end.current
    if (!node) return
    const watcher = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && hasNextPage && !isFetchingNextPage) void fetchNextPage()
      },
      { rootMargin: "1200px 0px" },
    )
    watcher.observe(node)
    return () => watcher.disconnect()
  }, [hasNextPage, isFetchingNextPage, fetchNextPage])

  const seen = new Set<string>()
  const items = (pages.data?.pages.flatMap((p) => p.items) ?? preview?.items ?? []).filter(
    (item) => !dismissed.has(item.id) && !seen.has(item.id) && !!seen.add(item.id),
  )
  const title = pages.data?.pages[0]?.title ?? preview?.title ?? named ?? ""
  const glow = items[0]?.cover

  return (
    <div className="relative mx-auto w-full max-w-[1100px] px-page pb-16 sm:px-10">
      {glow && (
        <img
          src={glow}
          alt=""
          aria-hidden
          className="pointer-events-none absolute inset-x-0 -top-24 -z-10 h-80 w-full scale-125 object-cover opacity-30 blur-3xl [mask-image:linear-gradient(black,transparent)]"
        />
      )}
      <BackLink parent={{ to: "/", label: "Search" }} className="mt-2 sm:mt-6" />
      {/* A pushed page's title, as on every other page: display, under the back button. */}
      {title ? (
        <h1 className="type-display pt-2 pb-2 text-balance">{title}</h1>
      ) : (
        <Skeleton className="mt-2 mb-2 h-10 w-48" />
      )}
      {pages.isError && !items.length && <ErrorState error={pages.error} retry={() => void pages.refetch()} className="py-16" />}
      <TileGrid className="mt-group">
        {items.map((item) => (
          <li key={item.id}>
            <ShelfCard item={item} />
          </li>
        ))}
      </TileGrid>
      <div ref={end} className="flex justify-center py-8">
        {isFetchingNextPage || (pages.isPending && !items.length) ? (
          <SkeletonTiles
            count={items.length ? 6 : 12}
            className="w-full grid-cols-2 gap-x-4 gap-y-6 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6"
          />
        ) : (
          pages.isError &&
          !!items.length && (
            <Button variant="outline" onClick={() => void fetchNextPage()}>
              <RotateCw /> Try again
            </Button>
          )
        )}
      </div>
    </div>
  )
}
