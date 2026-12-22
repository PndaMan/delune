import { useParams } from "@tanstack/react-router"
import { LoaderCircle } from "lucide-react"
import { useEffect, useRef } from "react"

import { ShelfCard } from "@/components/explore-shelves"
import { Button } from "@/components/ui/button"
import { errorText } from "@/lib/api"
import { useExplore, useShelfPages } from "@/lib/watch"

/** A whole shelf, page after page: the next one is asked for well before the end shows. */
export function ShelfPage() {
  const { id } = useParams({ from: "/shelf/$id" })
  const explore = useExplore()
  const preview = explore.data?.shelves?.find((s) => s.id === id)
  const pages = useShelfPages(id)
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
    (item) => !seen.has(item.id) && !!seen.add(item.id),
  )
  const title = pages.data?.pages[0]?.title ?? preview?.title ?? ""
  const glow = items[0]?.cover

  return (
    <div className="relative mx-auto w-full max-w-[1100px] px-page pb-16">
      {glow && (
        <img
          src={glow}
          alt=""
          aria-hidden
          className="pointer-events-none absolute inset-x-0 -top-24 -z-10 h-80 w-full scale-125 object-cover opacity-30 blur-3xl [mask-image:linear-gradient(black,transparent)]"
        />
      )}
      <h1 className="type-title mt-group mb-group">{title}</h1>
      {pages.isError && !items.length && <p className="type-detail text-destructive">{errorText(pages.error)}</p>}
      <ul className="grid grid-cols-2 gap-x-4 gap-y-6 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
        {items.map((item) => (
          <li key={item.id}>
            <ShelfCard item={item} />
          </li>
        ))}
      </ul>
      <div ref={end} className="flex justify-center py-8">
        {isFetchingNextPage || (pages.isPending && !items.length) ? (
          <LoaderCircle className="size-5 animate-spin text-muted-foreground" aria-label="Loading" />
        ) : (
          pages.isError &&
          !!items.length && (
            <Button variant="outline" onClick={() => void fetchNextPage()}>
              Try again
            </Button>
          )
        )}
      </div>
    </div>
  )
}
