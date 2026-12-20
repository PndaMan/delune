import { Link } from "@tanstack/react-router"
import { CircleCheck, Search } from "lucide-react"
import { useEffect } from "react"

import { Cover } from "@/components/cover"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { FollowButton } from "@/components/follow-button"
import { useMusicViews } from "@/components/music-views"
import { SoundcloudSection } from "@/components/soundcloud"
import { ConcertsRow } from "@/components/watch-rows"
import { Button } from "@/components/ui/button"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { ApiError } from "@/lib/api"
import { type ArtistAlbum, useArtist } from "@/lib/music"
import { useRememberOpened } from "@/lib/recent"
import { cn } from "@/lib/utils"
import { PageFrame } from "@/pages/placeholder-pages"

/** One artist: what your library has by them, and everything else they've released. */
export function ArtistPage({ name }: { name: string }) {
  const artist = useArtist(name)
  const views = useMusicViews()
  const remember = useRememberOpened()
  const opened = artist.data
  useEffect(() => {
    if (opened) remember({ kind: "artist", title: opened.name, artist: null, cover: opened.picture ?? null })
  }, [opened, remember])

  if (artist.isError && !(artist.error instanceof ApiError && artist.error.status === 404)) {
    return (
      <PageFrame title={name} wide>
        <ErrorState error={artist.error} retry={() => void artist.refetch()} />
      </PageFrame>
    )
  }
  if (artist.isError) {
    return (
      <PageFrame title={name} wide>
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
      <header className="flex flex-col gap-5 sm:flex-row sm:items-end sm:gap-7">
        <Cover
          src={info?.picture ?? undefined}
          pending={artist.isPending}
          alt=""
          className="size-40 shrink-0 rounded-full shadow-[0_24px_60px_-24px_rgb(0_0_0/0.9)] sm:size-52"
        />
        <div className="min-w-0 flex-1">
          <h1 className="type-display text-[40px] leading-[1.05] text-balance break-words sm:text-[52px]">
            {info?.name ?? name}
          </h1>
          <div className="mt-4 flex flex-wrap items-center gap-2">
            <FollowButton artist={info?.name ?? name} />
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    variant="outline"
                    size="icon"
                    className="size-9 rounded-full"
                    aria-label="Search Soulseek"
                    nativeButton={false}
                    render={<Link to="/" search={{ q: info?.name ?? name }} />}
                  />
                }
              >
                <Search />
              </TooltipTrigger>
              <TooltipContent>Search Soulseek</TooltipContent>
            </Tooltip>
          </div>
        </div>
      </header>

      {!!info?.in_library.length && (
        <Section title="In your library">
          <div className="grid grid-cols-2 gap-x-4 gap-y-6 sm:grid-cols-3 lg:grid-cols-4">
            {info.in_library.map((album) => (
              <AlbumTile
                key={album.id}
                artist={info.name}
                title={album.title}
                year={album.year}
                owned
                onOpen={() => views.openAlbum({ artist: info.name, title: album.title })}
              />
            ))}
          </div>
        </Section>
      )}

      {artist.isPending ? (
        <div className="mt-10 grid grid-cols-2 gap-4 sm:grid-cols-3 lg:grid-cols-4">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="aspect-square animate-pulse rounded-2xl bg-muted/40" />
          ))}
        </div>
      ) : (
        <>
          {!!releases.length && (
            <Section title="Albums">
              <Discography albums={releases} artist={info?.name ?? name} onOpen={views.openAlbum} />
            </Section>
          )}
          {!!rest.length && (
            <Section title="Singles and EPs">
              <Discography albums={rest} artist={info?.name ?? name} onOpen={views.openAlbum} />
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
  return <div className="mx-auto w-full max-w-[1100px] px-5 pt-10 pb-12 sm:px-10 sm:pt-14">{children}</div>
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="mt-10">
      <h2 className="type-title mb-4 text-[21px]">{title}</h2>
      {children}
    </section>
  )
}

function Discography({
  albums,
  artist,
  onOpen,
}: {
  albums: ArtistAlbum[]
  artist: string
  onOpen: (album: { artist: string; title: string }) => void
}) {
  return (
    <div className="grid grid-cols-2 gap-x-4 gap-y-6 pb-6 sm:grid-cols-3 lg:grid-cols-4">
      {albums.map((album) => (
        <AlbumTile
          key={`${album.title}-${album.year}`}
          artist={artist}
          title={album.title}
          year={album.year}
          cover={album.cover}
          owned={album.in_library}
          onOpen={() => onOpen({ artist, title: album.title })}
        />
      ))}
    </div>
  )
}

function AlbumTile({
  artist,
  title,
  year,
  cover,
  owned,
  onOpen,
}: {
  artist: string
  title: string
  year: number | null
  cover?: string | null
  owned?: boolean
  onOpen: () => void
}) {
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-label={`${title} by ${artist}`}
      className="group rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-4 focus-visible:ring-offset-background"
    >
      {/* No box around the tile: the covers line up with the headings. */}
      <Cover
        src={cover ?? undefined}
        alt=""
        className="aspect-square w-full rounded-xl transition-opacity group-hover:opacity-85"
      />
      <p className={cn("mt-2 line-clamp-2 text-[14.5px]", owned && "text-q-lossless")}>{title}</p>
      <p className="mt-0.5 flex items-center gap-1 text-[13px] text-muted-foreground">
        {year ?? ""}
        {owned && <CircleCheck className="size-3.5 text-q-lossless" aria-label="In library" />}
      </p>
    </button>
  )
}
