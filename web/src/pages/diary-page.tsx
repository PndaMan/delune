import { Link } from "@tanstack/react-router"

import { SectionHeader } from "@/components/section-header"
import { BackLink } from "@/components/back-link"
import { Cover } from "@/components/cover"
import { EmptyState, ErrorState, LoadingState } from "@/components/empty-state"
import { Stars } from "@/components/stars"
import { Button } from "@/components/ui/button"
import {
  type DiaryEntry,
  dayOf,
  groupByMonth,
  loggedLine,
  shownStars,
  useDiary,
  useDiaryAlbum,
  useRateAlbum,
  useRateSong,
} from "@/lib/diary"
import { albumParams } from "@/lib/library-checks"
import { useMe, useSignOut } from "@/lib/session"
import { PageFrame } from "@/pages/placeholder-pages"

/** Delune can't reach this person's Navidrome ratings: signing in again usually fixes it. */
function CantRate() {
  const me = useMe()
  const signOut = useSignOut()
  return (
    <div className="mt-4 flex items-center gap-3 type-footnote text-muted-foreground">
      <span className="flex-1">Can't reach your ratings</span>
      {me.mode === "navidrome" && (
        <Button variant="outline" onClick={() => signOut.mutate()}>
          Sign in again
        </Button>
      )}
    </div>
  )
}

function BackToDiary() {
  return <BackLink parent={{ to: "/diary", label: "Diary" }} className="mt-2 sm:mt-6" />
}

/** Albums you've logged, by month, newest first. */
export function DiaryPage() {
  const diary = useDiary()
  const data = diary.data

  return (
    <PageFrame title="Diary" back={{ to: "/settings", label: "Settings" }}>
      {data && !data.can_rate && <CantRate />}
      {diary.isPending ? (
        <LoadingState />
      ) : diary.isError ? (
        <ErrorState error={diary.error} retry={() => void diary.refetch()} />
      ) : diary.data.entries.length === 0 ? (
        <EmptyState illumination={0.2} title="Nothing logged yet" />
      ) : (
        groupByMonth(diary.data.entries).map((group) => (
          <section key={group.key} className="mt-section">
            <SectionHeader title={group.label} className="mb-0" />
            <ol>
              {group.entries.map((entry) => (
                <DiaryRow key={entry.id} entry={entry} />
              ))}
            </ol>
          </section>
        ))
      )}
    </PageFrame>
  )
}

function DiaryRow({ entry }: { entry: DiaryEntry }) {
  const { day, weekday } = dayOf(entry.logged_at)
  const stars = shownStars(entry)
  return (
    <li>
      <Link
        to="/diary/$albumId"
        params={{ albumId: entry.album_id }}
        className="-mx-3 flex items-center gap-4 rounded-2xl px-3 py-3 outline-none transition-colors hover:bg-card/60 focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span className="flex w-9 shrink-0 flex-col items-center leading-none">
          <span className="type-section font-semibold tabular-nums">{day}</span>
          <span className="mt-1 type-footnote text-muted-foreground">{weekday}</span>
        </span>
        <Cover src={entry.cover} alt="" className="cover-row" />
        <span className="min-w-0 flex-1">
          <span className="block truncate type-body font-medium">{entry.album}</span>
          <span className="block truncate type-footnote text-muted-foreground">
            {entry.artist ?? "Unknown artist"}
          </span>
          {stars && <Stars value={stars.value} faded={stars.suggested} size={13} className="mt-1" />}
        </span>
      </Link>
    </li>
  )
}

/** One album: its stars, and each song's. */
export function DiaryAlbumPage({ albumId }: { albumId: string }) {
  const album = useDiaryAlbum(albumId)
  const diary = useDiary()
  const rateAlbum = useRateAlbum(albumId)
  const rateSong = useRateSong(albumId)
  const canRate = diary.data?.can_rate ?? true

  if (album.isPending || album.isError) {
    return (
      <div className="mx-auto max-w-[900px] px-page sm:px-10">
        <BackToDiary />
        {album.isError ? <ErrorState error={album.error} retry={() => void album.refetch()} /> : <LoadingState />}
      </div>
    )
  }

  const data = album.data
  // While the new album rating is on its way, show it already.
  const pending = rateAlbum.isPending ? rateAlbum.variables : undefined
  const stars = pending ? { value: pending, suggested: false } : shownStars(data)
  const rate = canRate ? (n: number) => rateAlbum.mutate(n) : undefined

  return (
    <div className="mx-auto w-full max-w-[900px] px-page pb-24 sm:px-10">
      <BackToDiary />
      <div className="mt-group flex flex-col items-center text-center">
        {/* The album itself, as everywhere else an album shows. */}
        <Link
          to="/album/$artist/$title"
          params={albumParams(data.artist, data.album)}
          className="flex flex-col items-center rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <Cover src={data.cover} alt="" className="size-56 rounded-xl shadow-lg sm:size-64" />
          <h1 className="type-title mt-group text-balance">{data.album}</h1>
        </Link>
        <p className="mt-0.5 type-headline font-normal text-muted-foreground">{data.artist ?? "Unknown artist"}</p>
        {data.entry && <p className="mt-1 type-footnote text-muted-foreground">{loggedLine(data.entry.logged_at)}</p>}
        <div className="mt-group flex items-center gap-3">
          <Stars
            value={stars?.value ?? 0}
            faded={stars?.suggested}
            onRate={rate}
            size={28}
            label={data.album}
          />
          {stars?.suggested && canRate && (
            <Button size="sm" onClick={() => rateAlbum.mutate(stars.value)} disabled={rateAlbum.isPending}>
              Keep
            </Button>
          )}
        </div>
        {!canRate && <CantRate />}
      </div>

      <ol className="mt-section">
        {data.songs.map((song, i) => (
          <li key={song.id} className="flex items-center gap-4 border-b border-border/50 py-3 last:border-0">
            <span className="w-6 shrink-0 text-right type-footnote text-muted-foreground tabular-nums">
              {song.track ?? i + 1}
            </span>
            <span className="min-w-0 flex-1 truncate type-detail">{song.title}</span>
            <Stars
              value={song.rating ?? 0}
              onRate={canRate ? (rating) => rateSong.mutate({ songId: song.id, rating }) : undefined}
              size={15}
              label={song.title}
            />
          </li>
        ))}
      </ol>
    </div>
  )
}
