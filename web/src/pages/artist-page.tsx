import { Link } from "@tanstack/react-router"
import { Search } from "lucide-react"
import { useEffect } from "react"

import { AlbumTile, TileGrid } from "@/components/album-tile"
import { Cover } from "@/components/cover"
import { SectionHeader } from "@/components/section-header"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { FollowButton } from "@/components/follow-button"
import { BackLink } from "@/components/back-link"
import { SoundcloudSection } from "@/components/soundcloud"
import { ConcertsRow } from "@/components/watch-rows"
import { Button } from "@/components/ui/button"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { SkeletonTiles } from "@/components/ui/skeleton"
import { ApiError } from "@/lib/api"
import { type ArtistAlbum, useArtist } from "@/lib/music"
import { useRememberOpened } from "@/lib/recent"
import { PageFrame } from "@/pages/placeholder-pages"

/** One artist: what your library has by them, and everything else they've released. */
export function ArtistPage({ name }: { name: string }) {
  const artist = useArtist(name)
  const remember = useRememberOpened()
  const opened = artist.data
  useEffect(() => {
    if (opened) remember({ kind: "artist", title: opened.name, artist: null, cover: opened.picture ?? null })
  }, [opened, remember])

  if (artist.isError && !(artist.error instanceof ApiError && artist.error.status === 404)) {
    return (
      <PageFrame title={name} wide back={SEARCH}>
        <ErrorState error={artist.error} retry={() => void artist.refetch()} />
      </PageFrame>
    )
  }
  if (artist.isError) {
    return (
      <PageFrame title={name} wide back={SEARCH}>
        <EmptyState
          illumination={0.2}
          title={`Nothing found for “${name}”`}
          action={
            <Button nativeButton={false} render={<Link to="/" search={{ q: name }} />}>
              Search Soulseek anyway
            </Button>
          }
        />
      </PageFrame>
    )
  }

  const info = artist.data
  const releases = (info?.albums ?? []).filter((album) => album.kind === "album")
  const rest = (info?.albums ?? []).filter((album) => album.kind !== "album")

  return (
    <ArtistFrame>
      {/* Apple Music's order: the picture, the name, the one action, then the albums. */}
      <header className="flex flex-col gap-6 sm:flex-row sm:items-end sm:gap-8">
        <Cover
          src={info?.picture ?? undefined}
          pending={artist.isPending}
          alt=""
          className="size-40 shrink-0 rounded-full shadow-[0_24px_60px_-24px_rgb(0_0_0/0.9)] sm:size-52"
        />
        <div className="min-w-0 flex-1">
          <h1 className="type-display text-balance break-words">
            {info?.name ?? name}
          </h1>
          <div className="mt-6 flex flex-wrap items-center gap-3">
            <FollowButton artist={info?.name ?? name} />
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    variant="outline"
                    size="icon"
                    className="size-10 rounded-full"
                    aria-label="Find on Soulseek"
                    nativeButton={false}
                    render={<Link to="/" search={{ q: info?.name ?? name }} />}
                  />
                }
              >
                <Search />
              </TooltipTrigger>
              <TooltipContent>Find on Soulseek</TooltipContent>
            </Tooltip>
          </div>
        </div>
      </header>

      {!!info?.in_library.length && (
        <Section title="In your library">
          <TileGrid>
            {info.in_library.map((album) => (
              <li key={album.id}>
                <YearTile artist={info.name} title={album.title} year={album.year} owned />
              </li>
            ))}
          </TileGrid>
        </Section>
      )}

      {artist.isPending ? (
        <SkeletonTiles count={4} className="mt-section" />
      ) : (
        <>
          {!!releases.length && (
            <Section title="Albums">
              <Discography albums={releases} artist={info?.name ?? name} />
            </Section>
          )}
          {!!rest.length && (
            <Section title="Singles and EPs">
              <Discography albums={rest} artist={info?.name ?? name} />
            </Section>
          )}
        </>
      )}
      <ConcertsRow artist={info?.name ?? name} />
      <SoundcloudSection artist={info?.name ?? name} />
    </ArtistFrame>
  )
}

/** PageFrame's width and gutters, with the name under the picture instead of above it. */
function ArtistFrame({ children }: { children: React.ReactNode }) {
  return (
    <div className="mx-auto w-full max-w-[1100px] px-page pt-2 pb-16 sm:px-10 sm:pt-6">
      <BackLink parent={SEARCH} className="mb-4" />
      {children}
    </div>
  )
}

/** Where an artist opened from a link goes back to. */
const SEARCH = { to: "/", label: "Search" }

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="mt-section">
      <SectionHeader title={title} />
      {children}
    </section>
  )
}

function Discography({ albums, artist }: { albums: ArtistAlbum[]; artist: string }) {
  return (
    <TileGrid>
      {albums.map((album) => (
        <li key={`${album.title}-${album.year}`}>
          <YearTile artist={artist} title={album.title} year={album.year} cover={album.cover} owned={album.in_library} />
        </li>
      ))}
    </TileGrid>
  )
}

/** On an artist's own page the line under a title is its year; the cover says it's in the library. */
function YearTile({
  artist,
  title,
  year,
  cover,
  owned,
}: {
  artist: string
  title: string
  year: number | null
  cover?: string | null
  owned?: boolean
}) {
  return (
    <AlbumTile
      artist={artist}
      title={title}
      cover={cover}
      detail={year ?? ""}
      status={owned ? { kind: "in-library" } : undefined}
    />
  )
}
