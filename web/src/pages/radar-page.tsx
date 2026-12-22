import { useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { Bookmark } from "lucide-react"
import { useState } from "react"

import { AlbumTile, TileGrid, TileRow } from "@/components/album-tile"
import { SectionHeader } from "@/components/section-header"
import { EmptyState, ErrorState, LoadingState } from "@/components/empty-state"
import { FailedLine } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { type RadarRelease, useRadar } from "@/lib/alerts"
import { useMe } from "@/lib/session"
import { useStartOf } from "@/lib/optimistic"
import { useAddToWishlist } from "@/lib/wishlist"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"

const DAY = 86_400_000

function when(release: RadarRelease) {
  const date = new Date(`${release.release_date}T12:00:00`)
  const days = Math.round((date.getTime() - Date.now()) / DAY)
  if (days > 0) return days === 1 ? "Out tomorrow" : days < 14 ? `Out in ${days} days` : `Out ${date.toLocaleDateString(undefined, { day: "numeric", month: "short" })}`
  if (days === 0) return "Out today"
  if (days > -7) return days === -1 ? "Yesterday" : `${-days} days ago`
  return date.toLocaleDateString(undefined, { day: "numeric", month: "short", year: date.getFullYear() === new Date().getFullYear() ? undefined : "numeric" })
}

function group(release: RadarRelease) {
  if (release.upcoming) return "Coming soon"
  const age = Date.now() - new Date(`${release.release_date}T12:00:00`).getTime()
  if (age < 7 * DAY) return "This week"
  if (age < 31 * DAY) return "This month"
  return "Earlier"
}

const GROUPS = ["Coming soon", "This week", "This month", "Earlier"]

/** New and upcoming releases from the artists you follow. */
export function RadarPage() {
  const radar = useRadar()
  const releases = radar.data ?? []

  return (
    <PageFrame title="New releases" wide back={{ to: "/", label: "Search" }}>
      {radar.isPending ? (
        <LoadingState shape="tiles" />
      ) : radar.isError && !radar.data ? (
        <ErrorState error={radar.error} retry={() => void radar.refetch()} />
      ) : releases.length === 0 ? (
        <EmptyState
          illumination={0.3}
          title="Nothing new yet"
          action={
            <Button nativeButton={false} render={<Link to="/" search={{ wishlist: true }} />}>
              Follow an artist
            </Button>
          }
        />
      ) : (
        <div className="mt-group space-y-section pb-24">
          {GROUPS.map((title) => {
            const items = releases.filter((r) => group(r) === title)
            if (!items.length) return null
            return (
              <section key={title}>
                <SectionHeader title={title} />
                <TileGrid>
                  {items.map((release) => (
                    <ReleaseCard key={`${release.id}`} release={release} />
                  ))}
                </TileGrid>
              </section>
            )
          })}
        </div>
      )}
    </PageFrame>
  )
}

/** A few releases for the home screen. */
export function RadarStrip() {
  const radar = useRadar()
  const me = useMe()
  const releases = (radar.data ?? []).filter((r) => !r.in_library).slice(0, 12)
  if (!me.permissions.search || !releases.length) return null
  return (
    <section>
      <SectionHeader title="New releases" to="/radar" />
      <TileRow>
        {releases.map((release) => (
          <ReleaseCard key={release.id} release={release} compact />
        ))}
      </TileRow>
    </section>
  )
}

function ReleaseCard({ release, compact }: { release: RadarRelease; compact?: boolean }) {
  const add = useAddToWishlist()
  const client = useQueryClient()
  const query = `${release.artist} ${release.title}`
  // On the list the moment it's tapped; if the server says no, it comes off again with why.
  const adding = useStartOf(["wishlist"], query.toLowerCase())
  const [added, setAdded] = useState(false)
  const wished = release.wished || added || adding.starting
  const canWish = !release.in_library && !release.downloading

  return (
    <li className={compact ? "w-37 shrink-0 snap-start" : "min-w-0"}>
      <AlbumTile
        artist={release.artist}
        title={release.title}
        cover={release.cover}
        status={
          release.in_library
            ? { kind: "in-library" }
            : release.downloading
              ? { kind: "downloading", progress: 0 }
              : undefined
        }
      />
      <div className="flex min-h-8 items-center justify-between gap-1">
        <span className="truncate type-footnote text-muted-foreground">{when(release)}</span>
        {canWish && (
          <Button
            variant="ghost"
            size="icon"
            className="-mr-2 shrink-0"
            disabled={wished}
            aria-label={wished ? "On your wishlist" : "Add to wishlist"}
            title={wished ? "On your wishlist" : "Add to wishlist"}
            onClick={() =>
              add.mutate(
                { query, cover: release.cover },
                {
                  onSuccess: () => {
                    setAdded(true)
                    void client.invalidateQueries({ queryKey: ["radar"] })
                  },
                },
              )
            }
          >
            <Bookmark className={cn(wished && "fill-current text-primary")} />
          </Button>
        )}
      </div>
      {adding.reason && <FailedLine reason={adding.reason} onDismiss={adding.dismiss} />}
    </li>
  )
}
