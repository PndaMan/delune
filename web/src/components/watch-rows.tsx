import { Link } from "@tanstack/react-router"
import { ArrowDownToLine, ArrowRight, ArrowUpCircle, Gem, Ticket } from "lucide-react"
import { useState } from "react"

import { AlbumLink } from "@/components/library-check-state"
import { Choice } from "@/components/choice"
import { Cover } from "@/components/cover"
import { useMusicViews } from "@/components/music-views"
import { FailedLine } from "@/components/starting"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { errorText } from "@/lib/api"
import { plural } from "@/lib/format"
import { huntLabel } from "@/lib/hunts"
import { useShownHuntFor } from "@/lib/hunt-view"
import { startKey, useStartOf } from "@/lib/optimistic"
import { useMe } from "@/lib/session"
import { upgradeTo } from "@/lib/upgrades"
import { Spinner } from "@/components/ui/spinner"
import { SkeletonRows } from "@/components/ui/skeleton"
import {
  type Concert,
  concertWhen,
  type UpgradeAlbum,
  useConcerts,
  useExplore,
  useSetConcertCity,
  useUpgrade,
  useUpgradeAll,
  useUpgrades,
} from "@/lib/watch"

/** New albums from artists you follow or play: covers, each opening its album. */
export function OutNow() {
  const me = useMe()
  const views = useMusicViews()
  const explore = useExplore(me.permissions.search || me.permissions.request)
  const releases = explore.data?.new_releases ?? []
  if (!releases.length) return null
  return (
    <section>
      <h2 className="type-title mb-3 text-[20px]">Out now</h2>
      <ul className="-mx-page flex snap-x scroll-px-page gap-4 overflow-x-auto px-page pb-2 [scrollbar-width:thin]">
        {releases.map((release) => (
          <li key={release.id} className="w-[152px] shrink-0 snap-start">
            <button
              type="button"
              onClick={() => views.openAlbum({ artist: release.artist, title: release.album })}
              className="group w-full rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <Cover
                src={release.cover ?? undefined}
                alt=""
                className="aspect-square w-full rounded-xl shadow-md transition-transform group-hover:scale-[1.03]"
              />
              <span className="mt-2 block truncate text-[14px] font-medium">{release.album}</span>
              <span className="block truncate text-[12.5px] text-muted-foreground">{release.artist}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  )
}

/** Concerts near your city: in Explore for everyone you play, on an artist's page for them. */
export function ConcertsRow({ artist }: { artist?: string }) {
  const concerts = useConcerts(artist)
  const data = concerts.data
  if (!data?.city || !data.concerts.length) return null
  const shown = data.concerts.slice(0, artist ? 6 : 8)
  return (
    <section className={artist ? "mt-10" : undefined}>
      <h2 className="type-title mb-2 text-[20px]">Concerts near {data.city}</h2>
      <ul className="divide-y">
        {shown.map((concert) => (
          <ConcertLine key={concert.id} concert={concert} showArtist={!artist} />
        ))}
      </ul>
    </section>
  )
}

function ConcertLine({ concert, showArtist }: { concert: Concert; showArtist: boolean }) {
  const date = new Date(`${concert.date}T12:00:00`)
  return (
    <li className="flex items-center gap-4 py-3">
      <span className="w-11 shrink-0 text-center leading-none">
        <span className="block text-[22px] font-semibold tabular-nums">{date.getDate()}</span>
        <span className="mt-1 block text-[12px] text-muted-foreground">
          {date.toLocaleDateString(undefined, { month: "short" })}
        </span>
      </span>
      <span className="min-w-0 flex-1">
        {showArtist ? (
          <Link
            to="/artist/$name"
            params={{ name: concert.artist }}
            className="block truncate text-[15px] font-medium outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
          >
            {concert.artist}
          </Link>
        ) : (
          <span className="block truncate text-[15px] font-medium">{concert.venue ?? concertWhen(concert)}</span>
        )}
        <span className="block truncate text-[13px] text-muted-foreground">
          {showArtist ? [concertWhen(concert), concert.venue].filter(Boolean).join(", ") : concertWhen(concert)}
        </span>
      </span>
      {concert.tickets && (
        <Button
          variant="outline"
          size="sm"
          nativeButton={false}
          render={<a href={concert.tickets} target="_blank" rel="noopener noreferrer" />}
        >
          <Ticket /> Tickets
        </Button>
      )}
    </li>
  )
}

/** Your concert city: set it to hear about concerts near it, clear it to stop. */
export function ConcertCityRow() {
  const concerts = useConcerts()
  const save = useSetConcertCity()
  const [typed, setTyped] = useState("")
  const data = concerts.data
  if (!data?.available) return null
  return (
    <div className="mt-2 border-t py-3">
      <form
        className="flex items-center gap-3"
        onSubmit={(e) => {
          e.preventDefault()
          if (typed.trim()) save.mutate(typed.trim(), { onSuccess: () => setTyped("") })
        }}
      >
        <span className="min-w-0 flex-1 text-[15px]">Concerts</span>
        {data.city ? (
          <>
            <span className="truncate text-[15px] text-muted-foreground">{data.city}</span>
            <Button type="button" variant="outline" size="sm" disabled={save.isPending} onClick={() => save.mutate(null)}>
              Turn off
            </Button>
          </>
        ) : (
          <>
            <Input
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              placeholder="Your city"
              aria-label="Your city"
              maxLength={60}
              className="h-9 w-44"
            />
            <Button type="submit" size="sm" disabled={save.isPending || !typed.trim()}>
              Turn on
            </Button>
          </>
        )}
      </form>
      {save.isError && <p className="mt-2 text-sm text-destructive">{errorText(save.error)}</p>}
    </div>
  )
}

type Filter = "all" | "lossy" | "cd"

/** Library albums a better copy could replace: Upgrade one, or the next twenty. */
export function UpgradesPanel() {
  const me = useMe()
  const upgrades = useUpgrades(me.permissions.approve)
  const all = useUpgradeAll()
  // Upgrade all shows every album looking at once; if the server says no, why.
  const allFailure = useStartOf(["hunts"], "all")
  const [filter, setFilter] = useState<Filter>("all")
  if (upgrades.isError) return <p className="text-sm text-destructive">{errorText(upgrades.error)}</p>
  if (!upgrades.data) return <SkeletonRows count={2} art="cover" />
  const albums = upgrades.data.albums.filter((a) => filter === "all" || (filter === "lossy") === a.lossy)
  const mixed = upgrades.data.albums.some((a) => a.lossy) && upgrades.data.albums.some((a) => !a.lossy)
  const canHunt = me.permissions.search && me.permissions.download
  if (!upgrades.data.albums.length) {
    return (
      <p className="text-[15px] text-muted-foreground">
        {upgrades.data.checked_at ? "Nothing to upgrade" : "Looking through the library"}
      </p>
    )
  }
  return (
    <div>
      <div className="flex flex-wrap items-center gap-3">
        <span className="min-w-0 flex-1 text-[15px]">{plural(albums.length, "album")}</span>
        {mixed && (
          <Choice
            value={filter}
            onChange={setFilter}
            options={[
              { value: "all", label: "All" },
              { value: "lossy", label: "Lossy" },
              { value: "cd", label: "16-bit" },
            ]}
            label="Show"
            className="h-9"
          />
        )}
        {canHunt && (
          <Button onClick={() => all.mutate()}>
            <ArrowUpCircle /> Upgrade all
          </Button>
        )}
      </div>
      {allFailure.reason && (
        <FailedLine className="mt-2" reason={allFailure.reason} onRetry={() => all.mutate()} onDismiss={allFailure.dismiss} />
      )}
      <ul className="mt-2 divide-y">
        {albums.map((album) => (
          <UpgradeLine key={album.id} album={album} canHunt={canHunt} />
        ))}
      </ul>
    </div>
  )
}

function UpgradeLine({ album, canHunt }: { album: UpgradeAlbum; canHunt: boolean }) {
  // Shows as looking the moment Upgrade is tapped.
  const hunt = useShownHuntFor(album.artist, album.title)
  const upgrade = useUpgrade()
  const failure = useStartOf(["hunts"], startKey(album.id))
  const to = upgradeTo(album)
  return (
    <li className="flex items-center gap-3 py-3">
      <Cover src={album.cover ?? undefined} alt="" className="size-12 shrink-0 rounded-lg" />
      <span className="min-w-0 flex-1">
        <AlbumLink artist={album.artist} title={album.title} className="block truncate text-[15px] font-medium">
          {album.title}
        </AlbumLink>
        <span className="block truncate text-[13px] text-muted-foreground">{album.artist}</span>
        <span className="mt-0.5 flex items-center gap-2 text-[12.5px]">
          <span className={album.lossy ? "text-muted-foreground" : "text-q-lossless"}>{album.quality}</span>
          <ArrowRight className="size-3 text-muted-foreground" />
          <span className={to.tier === "hires" ? "text-q-hires" : "text-q-lossless"}>{to.label}</span>
          {to.found && <span className="text-muted-foreground">found</span>}
        </span>
        {failure.reason && <FailedLine className="mt-1" reason={failure.reason} onDismiss={failure.dismiss} />}
      </span>
      {hunt ? (
        <Button
          variant="outline"
          size="sm"
          nativeButton={false}
          render={<Link to={hunt.status === "review" ? "/review" : "/downloads"} />}
        >
          {hunt.status === "review" ? <Gem className="text-warning" /> : <Spinner />}
          {hunt.status === "review" ? "Ready to check" : huntLabel(hunt)}
        </Button>
      ) : (
        canHunt && (
          <Button variant="outline" size="sm" onClick={() => upgrade.mutate(album.id)}>
            {to.found ? <ArrowDownToLine /> : <ArrowUpCircle />} {to.found ? "Get" : "Upgrade"}
          </Button>
        )
      )}
    </li>
  )
}
