import { ChevronRight } from "lucide-react"
import { Link, useNavigate } from "@tanstack/react-router"

import { Cover } from "@/components/cover"
import { useMusicViews } from "@/components/music-views"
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
    <div className="mx-auto w-full max-w-[1100px] space-y-10 px-5 pb-16">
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
  const views = useMusicViews()
  const navigate = useNavigate()
  if (!opened.length) return null
  return (
    <section>
      <SectionHeader title="Recent" />
      <ul className="-mx-5 flex snap-x scroll-px-5 gap-4 overflow-x-auto px-5 pb-2 [scrollbar-width:thin]">
        {opened.map((item) => {
          const artist = item.kind === "artist"
          return (
            <li key={`${item.kind}:${item.artist ?? ""}:${item.title}`} className="w-[150px] shrink-0 snap-start">
              <button
                type="button"
                onClick={() =>
                  artist
                    ? void navigate({ to: "/artist/$name", params: { name: item.title } })
                    : views.openAlbum({ artist: item.artist, title: item.title })
                }
                className={cn(
                  "group w-full rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring",
                  artist ? "text-center" : "text-left",
                )}
              >
                <Cover
                  src={item.cover ?? undefined}
                  alt=""
                  className={cn(
                    "aspect-square w-full shadow-md transition-transform group-hover:scale-[1.03]",
                    artist ? "rounded-full" : "rounded-xl",
                  )}
                />
                <span className="mt-2 block truncate type-detail font-medium">{item.title}</span>
                {!artist && <span className="block truncate type-footnote text-muted-foreground">{item.artist}</span>}
              </button>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

function Row({ label, value, tone }: { label: string; value: React.ReactNode; tone?: "good" | "bad" }) {
  return (
    <li className="flex items-baseline justify-between gap-4 border-b border-border/60 py-3 type-row-title last:border-b-0">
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
  lossy: "bg-muted-foreground/50",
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
  const views = useMusicViews()
  const albums = recent.data ?? []
  if (!albums.length) return null
  return (
    <section>
      <SectionHeader title="Recently added" />
      <ul className="-mx-5 flex snap-x scroll-px-5 gap-4 overflow-x-auto px-5 pb-2 [scrollbar-width:thin]">
        {albums.map((album) => (
          <li key={album.id} className="w-[132px] shrink-0 snap-start sm:w-[152px]">
            <button
              type="button"
              onClick={() => views.openAlbum({ artist: album.artist, title: album.title })}
              className="group w-full rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Cover
                src={album.cover ?? undefined}
                alt=""
                className="aspect-square w-full rounded-xl shadow-md transition-transform group-hover:scale-[1.03]"
              />
              <span className="mt-2 block truncate type-detail font-medium">{album.title}</span>
              <span className="block truncate type-footnote text-muted-foreground">
                {[album.artist, album.year].filter(Boolean).join(", ")}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  )
}
