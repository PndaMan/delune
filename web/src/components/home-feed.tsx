import { ChevronRight } from "lucide-react"
import { Link } from "@tanstack/react-router"

import { AlbumTile, ArtistTile, TileRow, TileRowItem } from "@/components/album-tile"
import { SectionHeader } from "@/components/section-header"
import { useSoulseekStatus } from "@/components/soulseek-indicator"
import { Button } from "@/components/ui/button"
import { ExploreShelves } from "@/components/explore-shelves"
import { ConcertsRow, OutNow } from "@/components/watch-rows"
import { useLibraryStats, useRecentAlbums } from "@/lib/library-stats"
import { useRecentlyOpened } from "@/lib/recent"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { RadarStrip } from "@/pages/radar-page"

/**
 * Search's start page below the field: Soulseek only when it's down, what you opened lately,
 * new releases and what arrived lately, then the library in one number. Each part hides when empty.
 */
export function HomeFeed() {
  const me = useMe()
  return (
    <div className="mx-auto w-full max-w-[1100px] space-y-section px-page pb-16">
      <ServerProblem />
      <RecentlyOpened />
      <OutNow />
      <ExploreShelves />
      <RadarStrip />
      <ConcertsRow />
      <RecentlyAdded />
      {me.permissions.search && <LibraryHeadline />}
    </div>
  )
}

function RecentlyOpened() {
  const opened = useRecentlyOpened()
  if (!opened.length) return null
  return (
    <section>
      <SectionHeader title="Recent" />
      <TileRow>
        {opened.map((item) => (
          <TileRowItem key={`${item.kind}:${item.artist ?? ""}:${item.title}`}>
            {item.kind === "artist" ? (
              <ArtistTile name={item.title} picture={item.cover} />
            ) : (
              <AlbumTile artist={item.artist} title={item.title} cover={item.cover} />
            )}
          </TileRowItem>
        ))}
      </TileRow>
    </section>
  )
}

function Row({ label, value, tone }: { label: string; value: React.ReactNode; tone?: "good" | "bad" }) {
  return (
    <li className="flex items-baseline justify-between gap-4 border-b border-border/60 py-3 type-detail last:border-b-0">
      <span>{label}</span>
      <span
        className={cn(
          "truncate tabular-nums",
          tone === "good" ? "text-q-lossless" : tone === "bad" ? "text-destructive" : "text-muted-foreground",
        )}
      >
        {value}
      </span>
    </li>
  )
}

const TIER_COLOUR: Record<string, string> = {
  hires: "bg-q-hires",
  lossless: "bg-q-lossless",
  lossy: "bg-q-lossy",
}

/** The library as one number and its sound quality as a line of colour, like the iPhone app. */
function LibraryHeadline() {
  const stats = useLibraryStats()
  const s = stats.data
  if (!s || s.songs === 0) return null
  return (
    <section className="max-w-[760px]">
      <Link
        to="/stats"
        className="group block rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring"
        aria-label={`Your library: ${s.albums.toLocaleString()} albums`}
      >
        <span className="flex items-baseline gap-2">
          <span className="type-hero leading-none tabular-nums">{s.albums.toLocaleString()}</span>
          <span className="type-section font-normal text-muted-foreground">albums</span>
          <ChevronRight className="size-5 self-center text-muted-foreground transition-transform group-hover:translate-x-0.5" />
        </span>
        <span className="mt-3 flex h-1.5 gap-0.5 overflow-hidden rounded-full" aria-hidden>
          {s.qualities.map((q) => (
            <span
              key={q.label}
              className={cn("h-full rounded-full", TIER_COLOUR[q.tier ?? "lossy"])}
              style={{ width: `${(q.count / Math.max(s.songs, 1)) * 100}%` }}
            />
          ))}
        </span>
      </Link>
    </section>
  )
}

/** Only when Soulseek is down: a healthy server says nothing here. */
function ServerProblem() {
  const me = useMe()
  const soulseek = useSoulseekStatus()
  const runsServer = me.permissions.settings
  const state = soulseek.data?.state
  const notSetUp = state === "not-configured"
  const down = soulseek.isError || notSetUp || state === "stopped"
  const soulseekValue = soulseek.isError
    ? "Can't reach delune"
    : notSetUp
      ? "Not set up"
      : "Offline"
  if (!down) return null
  return (
    <section className="max-w-[760px]">
      <ul>
        <Row label="Soulseek" value={soulseekValue} tone="bad" />
      </ul>
      {notSetUp && runsServer && (
        <Button
          variant="outline"
          className="mt-3"
          nativeButton={false}
          render={<Link to="/settings/$section" params={{ section: "connections" }} />}
        >
          Connect Soulseek
        </Button>
      )}
    </section>
  )
}

function RecentlyAdded() {
  const recent = useRecentAlbums()
  const albums = recent.data ?? []
  if (!albums.length) return null
  return (
    <section>
      <SectionHeader title="Recently added" />
      <TileRow>
        {albums.map((album) => (
          <TileRowItem key={album.id}>
            <AlbumTile
              artist={album.artist}
              title={album.title}
              cover={album.cover}
              detail={[album.artist, album.year].filter(Boolean).join(", ")}
            />
          </TileRowItem>
        ))}
      </TileRow>
    </section>
  )
}
