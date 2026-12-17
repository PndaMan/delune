import { getRouteApi, Link, useNavigate } from "@tanstack/react-router"
import { ArrowDownToLine, Bookmark, LoaderCircle, Sparkles, Undo2, X } from "lucide-react"
import { useCallback, useEffect, useMemo, useRef, useState } from "react"

import { BestCopyButton } from "@/components/best-copy"
import { HomeFeed } from "@/components/home-feed"
import { PurchasesButton, PurchasesSheet } from "@/components/bandcamp"
import { EmptyState, ErrorState } from "@/components/empty-state"
import { Moon } from "@/components/moon"
import { PlaylistImport } from "@/components/playlist-import"
import { ReleaseModal } from "@/components/release-modal"
import { Cover } from "@/components/cover"
import { ResultFilters, type TierFilter } from "@/components/results/result-filters"
import { ResultHeader, ResultList } from "@/components/results/result-list"
import {
  AlbumStrip,
  ArtistBubble,
  ArtistGrid,
  KindToggle,
  type SearchKind,
  TrackList,
} from "@/components/results/search-kinds"
import { SearchField, type SearchFieldHandle } from "@/components/search-field"
import { WishlistSheet } from "@/components/wishlist-sheet"
import { describeSoulseek, useSoulseekStatus } from "@/components/soulseek-indicator"
import { Button } from "@/components/ui/button"
import { type Candidate, type Codec, PROVIDER_NAMES, type ResolvedLink, errorText } from "@/lib/api"
import { useExternalSource, useFetchWithCommand } from "@/lib/external"
import { useHiddenUsers } from "@/lib/hidden-users"
import { useMe } from "@/lib/session"
import { SearchContext, useAccentColour, useArtwork } from "@/lib/artwork"
import { plural } from "@/lib/format"
import { type HuntRequest, huntRequest } from "@/lib/hunts"
import { type AlbumHit, useMusicSearch } from "@/lib/music"
import { artistOfAlbums, namedArtist, trackHits } from "@/lib/search-kinds"
import { moonPhase } from "@/lib/moon-phase"
import { SORTS, type SortKey, tierOf, typicalTracks } from "@/lib/quality"
import { recentLabel, rememberLabel, useRecentSearches } from "@/lib/recent"
import { useAddToWishlist, useWishlist } from "@/lib/wishlist"
import { matchLink, relevance, ResolvedContext } from "@/lib/tracklist"
import { type SearchState, useSearch } from "@/lib/use-search"
import { cn } from "@/lib/utils"

const route = getRouteApi("/")

export function SearchPage() {
  const { q, exact, wishlist, purchases } = route.useSearch()
  const navigate = route.useNavigate()
  const search = useSearch(q ?? null, !!exact)
  const { recent, remember, forget } = useRecentSearches()

  const submit = useCallback(
    (value: string) => {
      remember(value)
      void navigate({ search: { q: value } })
    },
    [navigate, remember],
  )

  // Past searches for links show what the link was, not the URL.
  useEffect(() => {
    const link = search.resolved
    if (q && link) rememberLabel(q, [link.title, link.artist].filter(Boolean).join(", "))
  }, [q, search.resolved])

  const closeWishlist = () => void navigate({ search: (old) => ({ ...old, wishlist: undefined }) })
  const closePurchases = () => void navigate({ search: (old) => ({ ...old, purchases: undefined }) })
  if (!q) {
    return (
      <>
        <Idle onSubmit={submit} recent={recent} onForget={forget} />
        <HomeFeed />
        <WishlistSheet open={!!wishlist} onClose={closeWishlist} />
        <PurchasesSheet open={!!purchases} onClose={closePurchases} />
      </>
    )
  }
  // For links, artwork and library matching go by what the link points at, not the URL.
  const context = search.resolved
    ? [search.resolved.artist, search.resolved.album ?? search.resolved.title].filter(Boolean).join(" ")
    : q
  return (
    <SearchContext.Provider value={context}>
      <ResolvedContext.Provider value={search.resolved}>
        <Results
          key={`${q}${exact ? "\u0000exact" : ""}`}
          query={q}
          exact={!!exact}
          search={search}
          onSubmit={submit}
          onUndoFix={(typed) => void navigate({ search: { q: typed, exact: true } })}
        />
        <WishlistSheet open={!!wishlist} onClose={closeWishlist} />
        <PurchasesSheet open={!!purchases} onClose={closePurchases} />
      </ResolvedContext.Provider>
    </SearchContext.Provider>
  )
}

/** Opens the wishlist, with however many things are on it. */
function WishlistButton({ withLabel }: { withLabel?: boolean }) {
  const navigate = useNavigate()
  const me = useMe()
  const wishlist = useWishlist()
  const waiting = (wishlist.data ?? []).filter((item) => !item.download_id && !item.paused).length
  // The wishlist searches and downloads on your behalf; both are needed to use it.
  if (!me.permissions.search || !me.permissions.download) return null
  return (
    <Button
      variant={withLabel ? "outline" : "ghost"}
      size={withLabel ? "default" : "icon"}
      aria-label={waiting ? `Wishlist, ${waiting} waiting` : "Wishlist"}
      title="Wishlist"
      className="relative shrink-0"
      onClick={() => void navigate({ to: "/", search: (old: { q?: string }) => ({ ...old, wishlist: true }) })}
    >
      <Bookmark />
      {withLabel && "Wishlist"}
      {waiting > 0 && (
        <span
          className={cn(
            "flex h-[18px] min-w-[18px] items-center justify-center rounded-full bg-primary px-1 text-[11px] font-semibold text-primary-foreground",
            !withLabel && "absolute top-1 right-1",
          )}
        >
          {waiting > 99 ? "99+" : waiting}
        </span>
      )}
    </Button>
  )
}

function Idle({
  onSubmit,
  recent,
  onForget,
}: {
  onSubmit: (q: string) => void
  recent: string[]
  onForget: (q: string) => void
}) {
  const tonight = moonPhase()
  const me = useMe()
  const status = useSoulseekStatus()
  const soulseek = describeSoulseek(status.data, status.isError)

  return (
    <div className="relative mx-auto flex min-h-[calc((100dvh-var(--chrome-top)-var(--chrome-bottom))*0.8)] max-w-[760px] flex-col items-center justify-center px-5 py-8 sm:py-14">
      <div className="flex flex-col items-center text-center">
        {/* Kept to the height it really occupies, so the page still fits a phone. */}
        <div className="h-[135px] sm:h-[188px]">
          <div className="origin-top scale-[0.72] sm:scale-100">
            <Moon
              illumination={tonight.illumination}
              waxing={tonight.waxing}
              size={188}
              glow
              label={`${tonight.name}, ${Math.round(tonight.illumination * 100)} percent lit`}
            />
          </div>
        </div>
        <p className="mt-4 text-sm text-muted-foreground sm:mt-6">
          Tonight's moon is a {tonight.name.toLowerCase()}, {Math.round(tonight.illumination * 100)}% lit
        </p>
        <h1 className="type-display mt-5 text-[clamp(2.1rem,7.5vw,4.4rem)] text-balance sm:mt-8">
          Find something to listen to
        </h1>
      </div>

      <div className="mt-7 w-full sm:mt-10">
        {me.permissions.search ? (
          <SearchField size="lg" onSubmit={onSubmit} />
        ) : (
          <p className="rounded-2xl border bg-card/60 px-5 py-4 text-[15px] text-muted-foreground">
            Your account can't search yet. Ask whoever runs delune to give you search access.
          </p>
        )}
      </div>

      <div className="mt-4 flex flex-wrap justify-center gap-2">
        <WishlistButton withLabel />
        <PurchasesButton />
      </div>

      {soulseek.tone === "bad" && (
        <p className="mt-2 w-full rounded-xl border border-destructive/25 bg-destructive/8 px-4 py-3 text-sm">
          {soulseek.text}.{" "}
          {status.data?.state !== "not-configured" ? (
            "Searches won't return anything until this is fixed."
          ) : me.permissions.settings ? (
            <Link
              to="/settings/$section"
              params={{ section: "connections" }}
              className="font-medium underline underline-offset-4"
            >
              Connect a Soulseek account
            </Link>
          ) : (
            "Ask whoever runs delune to connect a Soulseek account."
          )}
        </p>
      )}

      {recent.length > 0 && (
        <div className="mt-6 flex w-full flex-wrap items-center gap-2 px-1">
          <span className="mr-1 text-sm text-muted-foreground">Recent</span>
          {recent.map((query) => (
            <span
              key={recentLabel(query) ?? query}
              className="group flex items-center rounded-full border bg-card/50 text-sm transition-colors hover:bg-accent"
            >
              <button
                type="button"
                onClick={() => onSubmit(query)}
                className="rounded-l-full py-1.5 pr-1 pl-3.5 outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                {query}
              </button>
              <button
                type="button"
                onClick={() => onForget(query)}
                className="rounded-r-full py-1.5 pr-2.5 pl-1 text-muted-foreground/60 outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                aria-label={`Remove ${query} from recent searches`}
              >
                <X className="size-3.5" />
              </button>
            </span>
          ))}
        </div>
      )}
    </div>
  )
}

function useProgress(search: SearchState) {
  const [now, setNow] = useState(Date.now())
  useEffect(() => {
    if (search.status !== "running") return
    const id = window.setInterval(() => setNow(Date.now()), 250)
    return () => window.clearInterval(id)
  }, [search.status])
  if (search.status === "done") return 1
  if (search.status !== "running" || !search.startedAt) return 0
  return Math.min(0.97, (now - search.startedAt) / (search.timeoutSecs * 1000))
}

function Results({
  query,
  exact,
  search,
  onSubmit,
  onUndoFix,
}: {
  query: string
  exact: boolean
  search: SearchState
  onSubmit: (q: string) => void
  onUndoFix: (typed: string) => void
}) {
  const [tier, setTier] = useState<TierFilter>("all")
  const [readyOnly, setReadyOnly] = useState(false)
  const [sort, setSort] = useState<SortKey>("quality")
  const [text, setText] = useState("")
  const [formats, setFormats] = useState<Set<Codec>>(new Set())
  const { hidden, unhide } = useHiddenUsers()
  const [selected, setSelected] = useState(0)
  const [keyboard, setKeyboard] = useState(false)
  const [open, setOpen] = useState<Candidate | null>(null)
  const [kind, setKind] = useState<SearchKind>("all")
  const field = useRef<SearchFieldHandle>(null)
  const progress = useProgress(search)
  // Deezer, for who and what the search names; not for pasted links.
  const music = useMusicSearch(search.resolved || looksLikeLink(query) ? "" : query, exact)
  const asked = search.correctedTo ?? query
  const artist = namedArtist(asked, music.data?.artists) ?? artistOfAlbums(asked, music.data?.albums)

  // Filters other than the quality tier apply before counting, so tier counts stay honest.
  const pool = useMemo(() => {
    const words = text.toLowerCase().split(/\s+/).filter(Boolean)
    const include = words.filter((w) => !w.startsWith("-"))
    const exclude = words.filter((w) => w.startsWith("-") && w.length > 1).map((w) => w.slice(1))
    const hiddenSet = new Set(hidden)
    return search.candidates.filter((c) => {
      if (hiddenSet.has(c.username)) return false
      if (formats.size && !(c.quality && formats.has(c.quality.codec))) return false
      if (!words.length) return true
      const haystack = `${c.parent ?? ""} ${c.folder} ${c.username}`.toLowerCase()
      return include.every((w) => haystack.includes(w)) && !exclude.some((w) => haystack.includes(w))
    })
  }, [search.candidates, text, formats, hidden])

  const availableFormats = useMemo(() => {
    const counts = new Map<Codec, number>()
    for (const c of search.candidates)
      if (c.quality) counts.set(c.quality.codec, (counts.get(c.quality.codec) ?? 0) + 1)
    return [...counts.entries()].sort((a, b) => b[1] - a[1])
  }, [search.candidates])

  const counts = useMemo(() => {
    const scoped = readyOnly ? pool.filter((c) => c.free_slot) : pool
    const result: Record<TierFilter, number> = { all: scoped.length, hires: 0, lossless: 0, lossy: 0, unknown: 0 }
    for (const c of scoped) result[tierOf(c.quality)]++
    return result
  }, [pool, readyOnly])

  const visible = useMemo(() => {
    const filtered = pool.filter((c) => (tier === "all" || tierOf(c.quality) === tier) && (!readyOnly || c.free_slot))
    const compare = SORTS[sort].compare(typicalTracks(search.candidates))
    // Folders that match the pasted link come first, whatever the sort.
    const link = search.resolved
    return filtered.sort((a, b) => relevance(matchLink(a, link)) - relevance(matchLink(b, link)) || compare(a, b))
  }, [pool, search.candidates, search.resolved, tier, readyOnly, sort])

  useEffect(() => setSelected((s) => Math.min(s, Math.max(0, visible.length - 1))), [visible.length])

  const tracks = useMemo(
    () =>
      trackHits(search.searchedFor ?? query, pool).filter(
        (hit) => (tier === "all" || tierOf(hit.file.quality) === tier) && (!readyOnly || hit.album.free_slot),
      ),
    [pool, query, search.searchedFor, tier, readyOnly],
  )
  const artists = useMemo(() => {
    const found = music.data?.artists ?? []
    // The artist up top, found through their albums, belongs in the list too.
    return artist && !found.some((a) => a.name === artist.name) ? [artist, ...found] : found
  }, [music.data?.artists, artist])
  // Deezer's albums: the named artist's first, when the search names one.
  const albums = useMemo(() => {
    const all = music.data?.albums ?? []
    if (!artist) return all.slice(0, 12)
    const theirs = all.filter((a) => a.artist.toLowerCase() === artist.name.toLowerCase())
    return (theirs.length ? theirs : all).slice(0, 12)
  }, [music.data?.albums, artist])
  const plainSearch = !search.resolved

  const onOpen = useCallback((c: Candidate) => setOpen(c), [])
  const onLeaveTop = useCallback(() => {
    setKeyboard(false)
    field.current?.focus()
  }, [])

  const top = visible[0] ?? search.candidates[0]
  const resolved = search.resolved
  const heroArt = useArtwork(
    resolved ? resolved.artist : (top?.parent ?? null),
    resolved ? (resolved.album ?? resolved.title) : (top?.title ?? null),
  )
  const accent = useAccentColour(heroArt.data?.thumb)
  const bestCopy = useMemo(
    () => albumToGet(search.correctedTo ?? query, resolved, albums, artist ? null : top, heroArt.data),
    [query, search.correctedTo, resolved, albums, artist, top, heroArt.data],
  )

  return (
    <div
      className="relative"
      style={accent ? ({ "--primary": accent, "--ring": accent } as React.CSSProperties) : undefined}
    >
      <div
        className="pointer-events-none absolute inset-x-0 top-0 h-[520px] transition-opacity duration-700"
        style={{
          background: `radial-gradient(60% 100% at 20% 0%, ${accent ?? "transparent"}, transparent 70%)`,
          opacity: accent ? 0.16 : 0,
        }}
        aria-hidden
      />

      <div className="sticky top-0 z-20 border-b border-transparent bg-background/75 backdrop-blur-xl supports-[backdrop-filter]:bg-background/55">
        <div className="mx-auto flex w-full max-w-[1200px] items-center gap-2 px-4 pt-4 pb-3 sm:px-8">
          <div className="min-w-0 flex-1">
            <SearchField
              ref={field}
              initialValue={search.correctedTo ?? query}
              onSubmit={onSubmit}
              hideHint
              progress={search.status === "running" || search.status === "done" ? progress : null}
              onArrowDown={() => {
                if (!visible.length) return
                ;(document.activeElement as HTMLElement | null)?.blur()
                setKeyboard(true)
                setSelected(0)
              }}
            />
          </div>
          <WishlistButton />
        </div>
      </div>

      <div className="relative mx-auto w-full max-w-[1200px] px-4 sm:px-8">
        <section className="flex items-center gap-6 pt-8 pb-8">
          {(top || resolved) && (
            <Cover
              src={heroArt.data?.cover}
              pending={heroArt.isPending}
              alt=""
              className="hidden size-28 rounded-2xl shadow-[0_24px_50px_-20px_rgb(0_0_0/0.9)] sm:block"
            />
          )}
          <div className="min-w-0">
            {resolved ? (
              <>
                <ResolvedHeading link={resolved} />
                {resolved.kind !== "playlist" && search.status === "done" && search.candidates.length === 0 && (
                  <FetchWithCommand link={resolved} url={query} />
                )}
                {resolved.kind !== "playlist" && <StatusLine search={search} visible={visible.length} query={query} />}
              </>
            ) : (
              <>
                <h1 className="type-display text-[clamp(1.9rem,4vw,2.75rem)] text-balance break-words">
                  {looksLikeLink(query) ? "Reading that link" : (search.correctedTo ?? query)}
                </h1>
                <StatusLine search={search} visible={visible.length} query={query} />
              </>
            )}
            {bestCopy && <BestCopyButton album={bestCopy} variant="default" className="mt-4 w-fit" />}
          </div>
        </section>

        {plainSearch && (
          <div className="-mt-2 mb-6 space-y-4">
            {artist && (kind === "all" || kind === "artists") && <ArtistBubble artist={artist} />}
            <KindToggle
              kind={kind}
              onKind={setKind}
              counts={{ artists: artists.length, albums: visible.length, tracks: tracks.length }}
            />
          </div>
        )}

        {plainSearch && kind === "artists" ? (
          <div className="pb-16">
            <ArtistGrid artists={artists} />
          </div>
        ) : resolved?.kind === "playlist" ? (
          <PlaylistImport link={resolved} url={query} />
        ) : search.status === "failed" ? (
          search.errorCode === "search-excluded" ? (
            <EmptyState
              illumination={0}
              title="Soulseek won't search for this"
              action={
                artist ? (
                  <Button nativeButton={false} render={<Link to="/artist/$name" params={{ name: artist.name }} />}>
                    See {artist.name}'s albums
                  </Button>
                ) : undefined
              }
            />
          ) : (
            <ErrorState message={search.error} retry={() => onSubmit(query)} />
          )
        ) : search.status === "done" && search.candidates.length === 0 && artist && (artist.listeners ?? 0) > 100_000 ? (
          // A well-known artist with nobody at all answering: Soulseek quietly drops some names.
          <EmptyState
            illumination={0.08}
            title={`Soulseek returned nothing for “${query}”`}
            action={
              <Button nativeButton={false} render={<Link to="/artist/$name" params={{ name: artist.name }} />}>
                See {artist.name}'s albums
              </Button>
            }
          />
        ) : search.status === "done" && search.candidates.length === 0 ? (
          <EmptyState
            illumination={0.08}
            title={`Nobody is sharing “${resolved?.title ?? query}” right now`}
            action={<KeepLooking query={search.searchedFor ?? query} />}
          />
        ) : (
          <>
            <ResultFilters
              tier={tier}
              onTier={setTier}
              counts={counts}
              readyOnly={readyOnly}
              onReadyOnly={setReadyOnly}
              sort={sort}
              onSort={setSort}
              text={text}
              onText={setText}
              formats={availableFormats}
              selectedFormats={formats}
              onToggleFormat={(codec) =>
                setFormats((current) => {
                  const next = new Set(current)
                  if (next.has(codec)) next.delete(codec)
                  else next.add(codec)
                  return next
                })
              }
              hiddenPeople={hidden.filter((u) => search.candidates.some((c) => c.username === u))}
              onUnhide={unhide}
            />
            {plainSearch && (kind === "all" || kind === "albums") && albums.length > 0 && (
              <div className="mt-6">
                <AlbumStrip albums={albums} title={artist ? `${artist.name}'s albums` : "Albums"} />
              </div>
            )}
            {plainSearch && kind === "all" && tracks.length > 0 && (
              <section className="mt-6">
                <h2 className="mb-3 text-[17px] font-semibold">Songs</h2>
                <TrackList hits={tracks} onOpen={onOpen} limit={4} onMore={() => setKind("tracks")} />
              </section>
            )}
            <div className="mt-6 pb-16">
              {plainSearch && kind === "all" && visible.length > 0 && (
                <h2 className="mb-3 text-[17px] font-semibold">Copies on Soulseek</h2>
              )}
              {search.candidates.length === 0 ? (
                <Waiting />
              ) : plainSearch && kind === "tracks" ? (
                <TrackList hits={tracks} onOpen={onOpen} />
              ) : visible.length === 0 ? (
                <p className="px-5 py-10 text-muted-foreground">No results match these filters.</p>
              ) : (
                <>
                  <ResultHeader />
                  <ResultList
                    candidates={visible}
                    selected={selected}
                    onSelect={setSelected}
                    onOpen={onOpen}
                    keyboard={keyboard}
                    onKeyboard={setKeyboard}
                    onLeaveTop={onLeaveTop}
                    paused={open !== null}
                  />
                  <p className="px-5 pt-6 text-[13px] text-muted-foreground/70 [@media(pointer:coarse)]:hidden">
                    Use ↑ ↓ to move through results and Enter to open one.
                  </p>
                </>
              )}
            </div>
          </>
        )}
      </div>

      <ReleaseModal candidate={open} onClose={() => setOpen(null)} />
      {search.correctedFrom && search.correctedTo && (
        <FixedBar fixed={search.correctedTo} onUndo={() => onUndoFix(search.correctedFrom ?? query)} />
      )}
    </div>
  )
}

/** The search fixed a typo: what it searched for instead, and a way back to what was typed. */
function FixedBar({ fixed, onUndo }: { fixed: string; onUndo: () => void }) {
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-[calc(var(--chrome-bottom)+0.75rem)] z-40 flex justify-center px-4 md:bottom-6">
      <div
        role="status"
        className="pointer-events-auto flex h-12 w-full max-w-md items-center gap-2 rounded-full border bg-card/80 pr-1.5 pl-5 shadow-[0_20px_60px_-15px_rgb(0_0_0/0.7)] backdrop-blur-xl animate-in fade-in slide-in-from-bottom-2"
      >
        <p className="min-w-0 flex-1 truncate text-[15px]">Fixed to {fixed}</p>
        <Button variant="ghost" className="rounded-full text-primary hover:text-primary" onClick={onUndo}>
          <Undo2 /> Undo
        </Button>
      </div>
    </div>
  )
}

/** A pasted link, named: title first, then who made it and where the link came from. */
/** Fetch a link with the program someone set up, when nobody on Soulseek has it. */
function FetchWithCommand({ link, url }: { link: ResolvedLink; url: string }) {
  const me = useMe()
  const source = useExternalSource(me.permissions.settings)
  const fetchIt = useFetchWithCommand()
  if (!source.data?.enabled || !source.data.program) return null
  if (fetchIt.isSuccess) {
    return (
      <p className="mt-3 text-[14px] text-q-lossless">
        Fetching with {source.data.program}.{" "}
        <Link to="/downloads" className="underline underline-offset-4">
          See downloads
        </Link>
      </p>
    )
  }
  return (
    <div className="mt-3">
      <Button
        variant="outline"
        disabled={fetchIt.isPending}
        onClick={() => fetchIt.mutate({ url, title: link.album ?? link.title, artist: link.artist })}
      >
        {fetchIt.isPending ? <LoaderCircle className="animate-spin" /> : <ArrowDownToLine />} Fetch with{" "}
        {source.data.program}
      </Button>
      {fetchIt.isError && <p className="mt-1.5 text-sm text-destructive">{errorText(fetchIt.error)}</p>}
    </div>
  )
}

function ResolvedHeading({ link }: { link: ResolvedLink }) {
  const kind = link.kind
  const facts = [
    link.artist,
    link.year,
    `${PROVIDER_NAMES[link.provider]} ${kind}`,
    kind === "playlist" && plural(link.tracks.length, "song"),
  ].filter(Boolean)
  return (
    <>
      <h1 className="type-display text-[clamp(1.9rem,4vw,2.75rem)] text-balance break-words">{link.title}</h1>
      <p className="mt-1 text-[17px] text-foreground/85">
        {facts.join(", ")}
        {link.kind === "track" && link.album ? <span className="text-muted-foreground"> from {link.album}</span> : null}
      </p>
      {link.musicbrainz && (
        <p className="mt-1 text-[13.5px] text-muted-foreground">
          <a
            href={
              link.musicbrainz.release_id
                ? `https://musicbrainz.org/release/${link.musicbrainz.release_id}`
                : `https://musicbrainz.org/release-group/${link.musicbrainz.release_group_id}`
            }
            target="_blank"
            rel="noreferrer"
            className="underline-offset-4 hover:text-foreground hover:underline"
          >
            On MusicBrainz
          </a>
          {link.musicbrainz.matched_by === "barcode"
            ? ", matched by barcode"
            : link.musicbrainz.matched_by === "isrc"
              ? ", matched by ISRC"
              : ""}
          {link.musicbrainz.original_year ? `. First released ${link.musicbrainz.original_year}` : ""}
        </p>
      )}
    </>
  )
}

/**
 * The album "Get best copy" in the hero gets: the pasted album, the Deezer album the
 * search names, or failing those the top copy's album. Nothing for an artist on their own.
 */
function albumToGet(
  query: string,
  link: ResolvedLink | null | undefined,
  albums: AlbumHit[],
  top: Candidate | undefined | null,
  art: { artist: string; album: string } | null | undefined,
): HuntRequest | null {
  if (link) {
    const album = link.kind === "album" ? link.title : link.kind === "track" ? link.album : null
    if (!link.artist || !album) return null
    return huntRequest({
      artist: link.artist,
      album,
      year: link.year,
      tracks:
        link.kind === "album"
          ? link.tracks.map((t, i) => ({ disc: 1, position: i + 1, title: t.title, duration_secs: t.duration_secs }))
          : [],
    })
  }
  const words = query.trim().toLowerCase()
  const named = albums.find((a) => a.title.length > 1 && words.includes(a.title.toLowerCase()))
  if (named) return huntRequest({ artist: named.artist, album: named.title, year: named.year, cover: named.cover })
  if (!top) return null
  const artist = art?.artist ?? top.parent
  const album = art?.album ?? top.title
  return artist && album ? huntRequest({ artist, album }) : null
}

function looksLikeLink(query: string) {
  return /^(spotify:|https?:\/\/)/i.test(query) || (!/\s/.test(query) && /^[\w.-]+\.[a-z]{2,}\//i.test(query))
}

function KeepLooking({ query }: { query: string }) {
  const me = useMe()
  const add = useAddToWishlist()
  if (!me.permissions.search || !me.permissions.download) return null
  if (add.isSuccess) {
    return (
      <p className="text-[15px] text-q-lossless">
        On your wishlist.{" "}
        <Link to="/" search={{ q: query, wishlist: true }} className="underline underline-offset-4">
          See the wishlist
        </Link>
      </p>
    )
  }
  return (
    <div className="flex flex-col items-center gap-2">
      <Button onClick={() => add.mutate({ query })} disabled={add.isPending}>
        <Sparkles /> Keep looking for it
      </Button>
      {add.isError && <p className="text-sm text-destructive">{errorText(add.error)}</p>}
    </div>
  )
}

function sameWords(a: string, b: string) {
  return a.trim().toLowerCase() === b.trim().toLowerCase()
}

function StatusLine({ search, visible, query }: { search: SearchState; visible: number; query: string }) {
  const total = search.candidates.length
  // A fixed typo is what was searched for; the bar at the bottom says so.
  const asked = search.correctedTo ?? query
  let text: string
  if (search.status === "running" && !search.searchedFor && looksLikeLink(query)) {
    text = "Finding out what this link points to"
  } else if (search.status === "running" && !total && search.searchedFor && !sameWords(search.searchedFor, asked)) {
    text = `Nothing yet, so trying fewer words: “${search.searchedFor}”`
  } else if (search.status === "running") {
    text = total
      ? `Listening for answers. ${plural(total, "release")} from ${plural(search.peers, "person", "people")} so far`
      : "Asking the Soulseek network. The first answers usually arrive within a few seconds"
  } else if (search.status === "done") {
    text = `${plural(total, "release")} from ${plural(search.peers, "person", "people")}`
    if (visible !== total) text += `, ${visible.toLocaleString()} shown`
    if (search.searchedFor && (search.resolved || !sameWords(search.searchedFor, asked))) {
      text += `, searched for “${search.searchedFor}”`
    }
  } else {
    text = ""
  }
  return (
    <p
      className={cn(
        "mt-1.5 text-[15px] text-muted-foreground",
        search.status === "running" && "animate-pulse [animation-duration:2.4s]",
      )}
    >
      {text}
    </p>
  )
}

function Waiting() {
  return (
    <div className="space-y-1" aria-hidden>
      {Array.from({ length: 6 }, (_, i) => (
        <div key={i} className="flex h-[70px] items-center gap-5 rounded-xl px-5" style={{ opacity: 1 - i * 0.14 }}>
          <div className="h-9 w-24 rounded-lg bg-muted/70" />
          <div className="flex-1 space-y-2">
            <div className="h-4 w-1/3 rounded bg-muted/70" />
            <div className="h-3 w-1/5 rounded bg-muted/50" />
          </div>
        </div>
      ))}
    </div>
  )
}
