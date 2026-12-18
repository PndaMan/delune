import { useQuery } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"

import { Cover } from "@/components/cover"
import { useMusicViews } from "@/components/music-views"
import { SectionHeader } from "@/components/section-header"
import { useSoulseekStatus } from "@/components/soulseek-indicator"
import { Button } from "@/components/ui/button"
import { ConcertsRow, OutNow } from "@/components/watch-rows"
import { api } from "@/lib/api"
import { useLibraryStats, useRecentAlbums } from "@/lib/library-stats"
import { useRecentlyOpened } from "@/lib/recent"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"
import { RadarStrip } from "@/pages/radar-page"

/**
 * Search's start page below the field: what you opened lately, the library and the server as
 * plain rows, then new releases and what arrived lately. Each part hides when empty.
 */
export function HomeFeed() {
  const me = useMe()
  return (
    <div className="mx-auto w-full max-w-[1100px] space-y-10 px-5 pb-16">
      <RecentlyOpened />
      {me.permissions.search && <LibraryRows />}
      <ServerRows />
      <OutNow />
      <RadarStrip />
      <ConcertsRow />
      <RecentlyAdded />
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
                <span className="mt-2 block truncate text-[14px] font-medium">{item.title}</span>
                <span className="block truncate text-[12.5px] text-muted-foreground">
                  {artist ? "Artist" : item.artist}
                </span>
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
    <li className="flex items-baseline justify-between gap-4 border-b border-border/60 py-3 text-[15.5px] last:border-b-0">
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

/** "2026-12" for this month, as the stats label imports by month. */
function thisMonth() {
  const now = new Date()
  return `${now.getUTCFullYear()}-${String(now.getUTCMonth() + 1).padStart(2, "0")}`
}

function LibraryRows() {
  const stats = useLibraryStats()
  const s = stats.data
  if (!s || s.songs === 0) return null
  const added = s.imports.find((m) => m.label === thisMonth())?.count ?? 0
  return (
    <section className="max-w-[760px]">
      <SectionHeader title="Library" to="/stats" />
      <ul>
        <Row label="Albums" value={s.albums.toLocaleString()} />
        <Row label="Artists" value={s.artists.toLocaleString()} />
        <Row label="Songs" value={s.songs.toLocaleString()} />
        {s.hires_albums > 0 && <Row label="Hi-res albums" value={s.hires_albums.toLocaleString()} />}
        {added > 0 && <Row label="Added this month" value={added.toLocaleString()} />}
      </ul>
    </section>
  )
}

function ServerRows() {
  const me = useMe()
  const soulseek = useSoulseekStatus()
  const stats = useLibraryStats()
  const runsServer = me.permissions.settings
  const health = useQuery({
    queryKey: ["health"],
    queryFn: ({ signal }) => api.health(signal),
    staleTime: 60 * 60_000,
    enabled: runsServer,
  })
  const state = soulseek.data?.state
  const notSetUp = state === "not-configured"
  const down = soulseek.isError || notSetUp || state === "stopped"
  const soulseekValue = soulseek.isError
    ? "Can't reach delune"
    : state === "online"
      ? "Online"
      : state === "connecting" || state === "reconnecting"
        ? "Connecting"
        : notSetUp
          ? "Not set up"
          : state === "stopped"
            ? "Offline"
            : null
  // Everyone sees when Soulseek is down; the rest is for whoever runs the server.
  if (!runsServer && !down) return null
  return (
    <section className="max-w-[760px]">
      <SectionHeader title="Server" />
      <ul>
        {soulseekValue && (
          <Row label="Soulseek" value={soulseekValue} tone={state === "online" ? "good" : down ? "bad" : undefined} />
        )}
        {runsServer && stats.data?.navidrome_version && (
          <Row label="Navidrome" value={stats.data.navidrome_version.split(" ")[0]} />
        )}
        {runsServer && health.data && <Row label="delune" value={health.data.version} />}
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
              <span className="mt-2 block truncate text-[14px] font-medium">{album.title}</span>
              <span className="block truncate text-[12.5px] text-muted-foreground">
                {[album.artist, album.year].filter(Boolean).join(", ")}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  )
}
