import { Link } from "@tanstack/react-router"
import { ChevronLeft } from "lucide-react"

import { Cover } from "@/components/cover"
import { EmptyState, ErrorState, LoadingState } from "@/components/empty-state"
import { Stars } from "@/components/stars"
import { Button } from "@/components/ui/button"
import {
  type DiaryEntry,
  type RatingConflict,
  dayOf,
  groupByMonth,
  loggedLine,
  shownStars,
  useDiary,
  useDiaryAlbum,
  useRateAlbum,
  useRateSong,
  useRatingConflicts,
  useResolveConflict,
} from "@/lib/diary"
import { useMe, useSignOut } from "@/lib/session"
import { PageFrame } from "@/pages/placeholder-pages"

/** Delune can't reach this person's Navidrome ratings: signing in again usually fixes it. */
function CantRate() {
  const me = useMe()
  const signOut = useSignOut()
  return (
    <div className="mt-4 flex items-center gap-3 text-[14px] text-muted-foreground">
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
  return (
    <Link
      to="/diary"
      className="-ml-1.5 inline-flex items-center gap-0.5 pt-8 text-[14px] text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring sm:pt-10"
    >
      <ChevronLeft className="size-4" /> Diary
    </Link>
  )
}

/** Albums you've logged, by month, newest first. */
export function DiaryPage() {
  const diary = useDiary()
  const data = diary.data
  const conflicts = data?.file_sync ? data.conflicts : 0

  return (
    <PageFrame title="Diary">
      {data && !data.can_rate && <CantRate />}
      {conflicts > 0 && (
        <Link
          to="/diary/conflicts"
          className="mt-4 flex items-center justify-between rounded-lg px-1 py-2 text-[15px] outline-none hover:text-primary focus-visible:ring-2 focus-visible:ring-ring"
        >
          <span>Conflicts</span>
          <span className="text-muted-foreground">{conflicts}</span>
        </Link>
      )}
      {diary.isPending ? (
        <LoadingState />
      ) : diary.isError ? (
        <ErrorState error={diary.error} retry={() => void diary.refetch()} />
      ) : diary.data.entries.length === 0 ? (
        <EmptyState illumination={0.2} title="Nothing logged yet" />
      ) : (
        groupByMonth(diary.data.entries).map((group) => (
          <section key={group.key} className="mt-8">
            <h2 className="type-title text-[22px]">{group.label}</h2>
            <ol className="mt-2">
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
        className="-mx-3 flex items-center gap-4 rounded-2xl px-3 py-2.5 outline-none transition-colors hover:bg-card/60 focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span className="flex w-9 shrink-0 flex-col items-center leading-none">
          <span className="text-[22px] font-semibold tabular-nums">{day}</span>
          <span className="mt-1 text-[12px] text-muted-foreground">{weekday}</span>
        </span>
        <Cover src={entry.cover} alt="" className="size-14 rounded-lg" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[15px] font-medium">{entry.album}</span>
          <span className="block truncate text-[13.5px] text-muted-foreground">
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

  if (album.isPending) return <LoadingState />
  if (album.isError) {
    return (
      <div className="mx-auto max-w-[900px] px-5 sm:px-10">
        <BackToDiary />
        <ErrorState error={album.error} retry={() => void album.refetch()} />
      </div>
    )
  }

  const data = album.data
  // While the new album rating is on its way, show it already.
  const pending = rateAlbum.isPending ? rateAlbum.variables : undefined
  const stars = pending ? { value: pending, suggested: false } : shownStars(data)
  const rate = canRate ? (n: number) => rateAlbum.mutate(n) : undefined

  return (
    <div className="mx-auto w-full max-w-[900px] px-5 pb-24 sm:px-10">
      <BackToDiary />
      <div className="mt-4 flex flex-col items-center text-center">
        <Cover src={data.cover} alt={data.album} className="size-56 rounded-xl shadow-lg sm:size-64" />
        <h1 className="type-title mt-6 text-[28px] text-balance">{data.album}</h1>
        <p className="mt-1 text-[16px] text-muted-foreground">{data.artist ?? "Unknown artist"}</p>
        {data.entry && <p className="mt-1 text-[13.5px] text-muted-foreground">{loggedLine(data.entry.logged_at)}</p>}
        <div className="mt-4 flex items-center gap-3">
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

      <ol className="mt-8">
        {data.songs.map((song, i) => (
          <li key={song.id} className="flex items-center gap-4 border-b border-border/50 py-2.5 last:border-0">
            <span className="w-6 shrink-0 text-right text-[13.5px] text-muted-foreground tabular-nums">
              {song.track ?? i + 1}
            </span>
            <span className="min-w-0 flex-1 truncate text-[15px]">{song.title}</span>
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

/** Songs whose file rating and Navidrome rating disagree: tap the one to keep. */
export function DiaryConflictsPage() {
  const diary = useDiary()
  const enabled = !!diary.data?.file_sync
  const conflicts = useRatingConflicts(enabled)

  return (
    <div className="mx-auto w-full max-w-[900px] px-5 pb-24 sm:px-10">
      <BackToDiary />
      <h1 className="type-display mt-2 text-[44px]">Conflicts</h1>
      {diary.isPending || (enabled && conflicts.isPending) ? (
        <LoadingState />
      ) : diary.isError ? (
        <ErrorState error={diary.error} retry={() => void diary.refetch()} />
      ) : conflicts.isError ? (
        <ErrorState error={conflicts.error} retry={() => void conflicts.refetch()} />
      ) : !conflicts.data?.length ? (
        <EmptyState illumination={1} title="All settled" />
      ) : (
        <ol className="mt-6">
          {conflicts.data.map((conflict) => (
            <ConflictRow key={conflict.id} conflict={conflict} />
          ))}
        </ol>
      )}
    </div>
  )
}

function ConflictRow({ conflict }: { conflict: RatingConflict }) {
  const resolve = useResolveConflict()
  const keep = (side: "navidrome" | "file") => resolve.mutate({ id: conflict.id, keep: side })
  return (
    <li className="flex flex-wrap items-center gap-4 border-b border-border/50 py-3 last:border-0">
      <Cover src={conflict.cover} alt="" className="size-12 rounded-lg" />
      <span className="min-w-36 flex-1">
        <span className="block truncate text-[15px] font-medium">{conflict.title}</span>
        <span className="block truncate text-[13.5px] text-muted-foreground">
          {conflict.artist ?? "Unknown artist"}
        </span>
      </span>
      <span className="ml-16 flex gap-2 sm:ml-0">
        {(
          [
            ["navidrome", "Navidrome", conflict.navidrome],
            ["file", "File", conflict.file],
          ] as const
        ).map(([side, label, stars]) => (
          <Button
            key={side}
            variant="outline"
            className="h-auto flex-col gap-1 px-3 py-1.5"
            onClick={() => keep(side)}
            disabled={resolve.isPending}
            aria-label={`Keep ${label === "File" ? "the file's" : "Navidrome's"}, ${stars === 1 ? "1 star" : `${stars} stars`}`}
          >
            {label}
            <Stars value={stars} size={11} />
          </Button>
        ))}
      </span>
    </li>
  )
}
