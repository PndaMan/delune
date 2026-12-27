import { getRouteApi, Link } from "@tanstack/react-router"
import { ArrowDownToLine, Bookmark, History, Undo2, X } from "lucide-react"
import { useQueryClient } from "@tanstack/react-query"
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react"

import { SectionHeader } from "@/components/section-header"
import { BestCopyButton } from "@/components/best-copy"
import { HomeFeed } from "@/components/home-feed"
import { PurchasesButton, PurchasesSheet } from "@/components/bandcamp"
import { EmptyLine, EmptyState, ErrorState } from "@/components/empty-state"
import { PlaylistImport } from "@/components/playlist-import"
import { ReleasePage } from "@/components/release-modal"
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
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { SkeletonRows } from "@/components/ui/skeleton"
import { type Candidate, type Codec, type DownloadJob, PROVIDER_NAMES, type ResolvedLink, errorText } from "@/lib/api"
import { jobForAlbum, jobForCandidate } from "@/lib/downloads"
import { type LibraryMatch, libraryAlbumOf, libraryKey } from "@/lib/library"
import { albumParams } from "@/lib/library-checks"
import { useExternalSource, useFetchWithCommand } from "@/lib/external"
import { useHiddenUsers } from "@/lib/hidden-users"
import { useMe } from "@/lib/session"
import { SearchContext, useAccentColour, useArtwork } from "@/lib/artwork"
import { plural } from "@/lib/format"
import { type HuntRequest, huntRequest, soulseekEmpty } from "@/lib/hunts"
import { type AlbumHit, useMusicSearch } from "@/lib/music"
import { artistOfAlbums, namedArtist, narrowTo, trackHits } from "@/lib/search-kinds"
import { fullRelease, SORTS, type SortKey, tierOf } from "@/lib/quality"
import { recentLabel, rememberLabel, useRecentSearches } from "@/lib/recent"
import { useAddToWishlist, useOpenWishlist, useWishlist } from "@/lib/wishlist"
import { peekLink, pendingRelevance, ResolvedContext, scheduleLinks, useLinkVersion } from "@/lib/tracklist"
import { type SearchState, searchAgain, useSearch } from "@/lib/use-search"
import { useRemembered } from "@/lib/remembered"
import { cn } from "@/lib/utils"

const route = getRouteApi("/")

export function SearchPage() {
  const { q, exact, purchases, copy, song } = route.useSearch()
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

  const closePurchases = () => void navigate({ search: (old) => ({ ...old, purchases: undefined }) })
  if (!q) {
    return (
      <>
        <Idle onSubmit={submit} recent={recent} onForget={forget} />
        <HomeFeed />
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
          copy={copy}
          song={song}
          search={search}
          onSubmit={submit}
          onUndoFix={(typed) => void navigate({ search: { q: typed, exact: true } })}
          onClear={() => void navigate({ search: {} })}
        />
        <PurchasesSheet open={!!purchases} onClose={closePurchases} />
      </ResolvedContext.Provider>
    </SearchContext.Provider>
  )
}

/** Opens the wishlist, with however many things are on it. */
function WishlistButton({ withLabel }: { withLabel?: boolean }) {
  const openWishlist = useOpenWishlist()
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
      onClick={openWishlist}
    >
      <Bookmark />
      {withLabel && "Wishlist"}
      {waiting > 0 && (
        <span
          className={cn(
            "flex h-[18px] min-w-[18px] items-center justify-center rounded-full bg-primary px-1 type-caption font-semibold text-primary-foreground",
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
  const me = useMe()
  return (
    <div className="mx-auto w-full max-w-[1100px] px-5 pt-10 pb-10 sm:pt-14">
      <div className="flex items-end justify-between gap-4 pb-4">
        <h1 className="type-display">Search</h1>
        <div className="flex shrink-0 items-center gap-1 pb-2">
          <PurchasesButton />
          <WishlistButton />
        </div>
      </div>
      <div className="max-w-[760px]">
        {me.permissions.search ? (
          <SearchField size="lg" onSubmit={onSubmit} />
        ) : (
          <p className="py-4 type-body text-muted-foreground">Your account can't search yet.</p>
        )}
        {recent.length > 0 && (
          <ul className="mt-1">
            {recent.slice(0, 4).map((query) => (
              <li key={query} className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => onSubmit(query)}
                  className="flex min-w-0 flex-1 items-center gap-3 rounded-lg py-2 text-left type-body outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <History className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  <span className="truncate">{recentLabel(query) ?? query}</span>
                </button>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  onClick={() => onForget(query)}
                  aria-label={`Remove ${recentLabel(query) ?? query} from recent searches`}
                  className="text-muted-foreground"
                >
                  <X />
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}

/** How far along the search is, 0 to 1, read now. */
function progressOf(search: SearchState): number {
  if (search.status === "done") return 1
  if (search.status !== "running" || !search.startedAt) return 0
  return Math.min(0.97, (Date.now() - search.startedAt) / (search.timeoutSecs * 1000))
}

function Results({
  query,
  exact,
  copy,
  song,
  search,
  onSubmit,
  onUndoFix,
  onClear,
}: {
  query: string
  exact: boolean
  /** The copy open as its own page, and which of its songs, if one. */
  copy?: string
  song?: string
  search: SearchState
  onSubmit: (q: string) => void
  onUndoFix: (typed: string) => void
  /** The field's clear button: back to Search's start page. */
  onClear: () => void
}) {
  const me = useMe()
  // The filters are still set when you come back from an album or a copy.
  const scope = `${exact ? 1 : 0}${query}`
  const [tier, setTier] = useRemembered<TierFilter>(scope, "tier", "all")
  const [readyOnly, setReadyOnly] = useRemembered(scope, "ready", false)
  const [sort, setSort] = useRemembered<SortKey>(scope, "sort", "quality")
  const [text, setText] = useRemembered(scope, "text", "")
  const [formats, setFormats] = useRemembered<Set<Codec>>(scope, "formats", new Set())
  const { hidden, unhide } = useHiddenUsers()
  const [selected, setSelected] = useRemembered(scope, "selected", 0)
  const [keyboard, setKeyboard] = useState(false)
  const [kind, setKind] = useRemembered<SearchKind>(scope, "kind", "all")
  // A copy opens as its own page (`?copy=`), so back comes here with everything as it was.
  const navigate = route.useNavigate()
  const open = useMemo(() => {
    const found = copy ? search.candidates.find((c) => c.id === copy) : undefined
    const file = found && song ? found.files.find((f) => f.path === song) : undefined
    return found ? (file ? narrowTo(found, file) : found) : null
  }, [copy, song, search.candidates])
  // A copy that's gone (a reload after its search was forgotten): just the results.
  useEffect(() => {
    if (copy && !open && search.status !== "running")
      void navigate({ search: (old) => ({ ...old, copy: undefined, song: undefined }), replace: true })
  }, [copy, open, search.status, navigate])
  const field = useRef<SearchFieldHandle>(null)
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

  // Folders are compared with the pasted link between frames, as they arrive, never in a render.
  useEffect(() => scheduleLinks(pool, search.resolved), [pool, search.resolved])
  const linkVersion = useLinkVersion()
  const visible = useMemo(() => {
    const filtered = pool.filter((c) => (tier === "all" || tierOf(c.quality) === tier) && (!readyOnly || c.free_slot))
    const compare = SORTS[sort].compare(fullRelease(search.candidates, search.resolved))
    // Folders that match the pasted link come first, whatever the sort; those still to compare
    // last, re-ranked as each turn of comparisons finishes (linkVersion).
    const link = linkVersion >= 0 ? search.resolved : null
    const rank = new Map(filtered.map((c) => [c, pendingRelevance(peekLink(c, link))]))
    return filtered.sort((a, b) => (rank.get(a) ?? 0) - (rank.get(b) ?? 0) || compare(a, b))
  }, [pool, search.candidates, search.resolved, tier, readyOnly, sort, linkVersion])

  useEffect(() => setSelected((s) => Math.min(s, Math.max(0, visible.length - 1))), [visible.length, setSelected])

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

  const openCopy = useCallback(
    (c: Candidate) => {
      // One song of a copy keeps which song it was.
      const whole = search.candidates.find((x) => x.id === c.id)
      const song = whole && whole !== c ? c.files.find((f) => f.audio)?.path : undefined
      void navigate({ search: (old) => ({ ...old, copy: c.id, song }) })
    },
    [navigate, search.candidates],
  )
  // A copy of what the library has opens the library's album, by the row's last answer.
  const client = useQueryClient()
  const context = useContext(SearchContext)
  const onOpen = useCallback(
    (c: Candidate) => {
      const jobs = client.getQueryData<DownloadJob[]>(["downloads"]) ?? []
      const library = client.getQueryData<LibraryMatch>(libraryKey(c.parent, c.title, context))
      const album = jobForCandidate(jobs, c) || jobForAlbum(jobs, c) ? null : libraryAlbumOf(c, library)
      if (!album) return openCopy(c)
      void navigate({ to: "/album/$artist/$title", params: albumParams(album.artist, album.title), search: {} })
    },
    [client, context, navigate, openCopy],
  )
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
    <>
    {open && <ReleasePage candidate={open} parent={{ to: "/", label: "Search", search: { q: query } }} />}
    {/* Hidden, not gone, under an open copy: back finds the results as they were. */}
    <div
      className="relative"
      hidden={!!open}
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
        <div className="mx-auto flex w-full max-w-[1200px] items-center gap-2 px-page pt-4 pb-3 sm:px-10">
          <div className="min-w-0 flex-1">
            <SearchField
              ref={field}
              initialValue={search.correctedTo ?? query}
              onSubmit={onSubmit}
              onClear={onClear}
              hideHint
              progress={search.status === "running" || search.status === "done" ? () => progressOf(search) : null}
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

      <div className="relative mx-auto w-full max-w-[1200px] px-page pb-16 sm:px-10">
        <section className="flex items-center gap-6 pt-6 sm:pt-8">
          {(top || resolved) && (
            <Cover
              src={heroArt.data?.thumb}
              eager
              pending={heroArt.isPending}
              alt=""
              className="hidden size-28 rounded-2xl shadow-[0_24px_50px_-20px_rgb(0_0_0/0.9)] sm:block"
            />
          )}
          <div className="min-w-0">
            {resolved ? (
              <>
                <ResolvedHeading link={resolved} />
                {resolved.kind !== "playlist" && !bestCopy && soulseekEmpty(search) && (
                  <FetchWithCommand link={resolved} url={query} />
                )}
                {resolved.kind !== "playlist" && <StatusLine search={search} visible={visible.length} query={query} />}
              </>
            ) : (
              <>
                <h1 className="type-display text-balance break-words">
                  {looksLikeLink(query) ? "Reading that link" : (search.correctedTo ?? query)}
                </h1>
                <StatusLine search={search} visible={visible.length} query={query} />
              </>
            )}
            {bestCopy && (
              <BestCopyButton
                album={bestCopy}
                variant="default"
                className="mt-6 w-fit"
                soulseekEmpty={soulseekEmpty(search)}
              />
            )}
          </div>
        </section>

        {plainSearch && (
          <div className="mt-group space-y-4">
            {artist && (kind === "all" || kind === "artists") && <ArtistBubble artist={artist} />}
            <KindToggle
              kind={kind}
              onKind={setKind}
              counts={{ artists: artists.length, albums: visible.length, tracks: tracks.length }}
            />
          </div>
        )}

        {plainSearch && kind === "artists" ? (
          <div className="mt-section">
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
                  <Button
                    variant={bestCopy ? "outline" : "default"}
                    nativeButton={false}
                    render={<Link to="/artist/$name" params={{ name: artist.name }} />}
                  >
                    See {artist.name}'s albums
                  </Button>
                ) : undefined
              }
            />
          ) : (
            <ErrorState
              message={search.error}
              retry={() => searchAgain(query, exact)}
              fix={
                me.permissions.settings && search.errorCode?.startsWith("soulseek-") ? (
                  <Button
                    nativeButton={false}
                    render={<Link to="/settings/$section" params={{ section: "connections" }} />}
                  >
                    Open Connections
                  </Button>
                ) : undefined
              }
            />
          )
        ) : search.status === "done" && search.candidates.length === 0 && artist && (artist.listeners ?? 0) > 100_000 ? (
          // A well-known artist with nobody at all answering: Soulseek quietly drops some names.
          <EmptyState
            illumination={0.08}
            title={`Soulseek returned nothing for “${query}”`}
            action={
              <Button
                    variant={bestCopy ? "outline" : "default"}
                    nativeButton={false}
                    render={<Link to="/artist/$name" params={{ name: artist.name }} />}
                  >
                See {artist.name}'s albums
              </Button>
            }
          />
        ) : search.status === "done" && search.candidates.length === 0 ? (
          <EmptyState
            illumination={0.08}
            title={`Nobody is sharing “${resolved?.title ?? query}” right now`}
            action={<KeepLooking query={search.searchedFor ?? query} quiet={!!bestCopy} />}
          />
        ) : (
          // Albums from Deezer first; the filters sit with the lists they narrow (songs and copies).
          <div className="mt-section space-y-section">
            {plainSearch && (kind === "all" || kind === "albums") && albums.length > 0 && (
              <AlbumStrip albums={albums} title={artist ? `${artist.name}'s albums` : "Albums"} />
            )}
            <div className="space-y-group">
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
              {plainSearch && kind === "all" && tracks.length > 0 && (
                <section>
                  <SectionHeader title="Songs" />
                  <TrackList hits={tracks} onOpen={onOpen} limit={4} onMore={() => setKind("tracks")} />
                </section>
              )}
              <section className={plainSearch && kind === "all" && tracks.length > 0 ? "pt-4" : undefined}>
                {plainSearch && kind === "all" && visible.length > 0 && (
                  <SectionHeader title="Copies on Soulseek" />
                )}
                {search.candidates.length === 0 ? (
                  <Waiting />
                ) : plainSearch && kind === "tracks" ? (
                  <TrackList hits={tracks} onOpen={onOpen} />
                ) : visible.length === 0 ? (
                  <EmptyLine>No copies match these filters</EmptyLine>
                ) : (
                  <>
                    <ResultHeader />
                    <ResultList
                      candidates={visible}
                      selected={selected}
                      onSelect={setSelected}
                      onOpen={onOpen}
                      onOpenCopy={openCopy}
                      keyboard={keyboard}
                      onKeyboard={setKeyboard}
                      onLeaveTop={onLeaveTop}
                      paused={open !== null}
                    />
                  </>
                )}
              </section>
            </div>
          </div>
        )}
      </div>

      {search.correctedFrom && search.correctedTo && (
        <FixedBar fixed={search.correctedTo} onUndo={() => onUndoFix(search.correctedFrom ?? query)} />
      )}
    </div>
    </>
  )
}

/** The search fixed a typo: what it searched for instead, and a way back to what was typed. */
function FixedBar({ fixed, onUndo }: { fixed: string; onUndo: () => void }) {
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-[calc(var(--chrome-bottom)+0.75rem)] z-40 flex justify-center px-4 md:bottom-6">
      <div
        role="status"
        className="pointer-events-auto flex h-12 w-full max-w-md items-center gap-2 rounded-full border bg-card/80 pr-2 pl-5 shadow-[0_20px_60px_-15px_rgb(0_0_0/0.7)] backdrop-blur-xl animate-in fade-in slide-in-from-bottom-2"
      >
        <p className="min-w-0 flex-1 truncate type-body">Fixed to {fixed}</p>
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
  if (!source.data?.enabled || !source.data.name) return null
  if (fetchIt.isSuccess) {
    return (
      <p className="mt-3 type-detail text-q-lossless">
        Fetching with {source.data.name}.{" "}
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
        {fetchIt.isPending ? <Spinner /> : <ArrowDownToLine />} Fetch with{" "}
        {source.data.name}
      </Button>
      {fetchIt.isError && <p className="mt-1 type-detail text-destructive">{errorText(fetchIt.error)}</p>}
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
      <h1 className="type-display text-balance break-words">{link.title}</h1>
      <p className="mt-1 type-headline font-normal text-foreground">
        {facts.join(", ")}
        {link.kind === "track" && link.album ? <span className="text-muted-foreground"> from {link.album}</span> : null}
      </p>
      {link.musicbrainz && (
        <p className="mt-1 type-detail text-muted-foreground">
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

/** Get best copy, when it's on screen, stays the one filled button. */
function KeepLooking({ query, quiet }: { query: string; quiet?: boolean }) {
  const me = useMe()
  const add = useAddToWishlist()
  if (!me.permissions.search || !me.permissions.download) return null
  if (add.isSuccess) {
    return (
      <p className="type-body text-q-lossless">
        On your wishlist.{" "}
        <Link to="/" search={{ q: query, wishlist: true }} className="underline underline-offset-4">
          See the wishlist
        </Link>
      </p>
    )
  }
  return (
    <div className="flex flex-col items-center gap-2">
      <Button variant={quiet ? "outline" : "default"} onClick={() => add.mutate({ query })} disabled={add.isPending}>
        <Bookmark /> Add to wishlist
      </Button>
      {add.isError && <p className="type-detail text-destructive">{errorText(add.error)}</p>}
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
    text = "Reading the link…"
  } else if (search.status === "running" && !total && search.searchedFor && !sameWords(search.searchedFor, asked)) {
    text = `Trying “${search.searchedFor}”`
  } else if (search.status === "running") {
    text = total
      ? plural(total, "release")
      : "Asking Soulseek…"
  } else if (search.status === "done") {
    text = visible !== total ? `${visible.toLocaleString()} of ${plural(total, "release")}` : plural(total, "release")
    if (search.searchedFor && (search.resolved || !sameWords(search.searchedFor, asked))) {
      text += `, searched for “${search.searchedFor}”`
    }
  } else {
    text = ""
  }
  return (
    <p
      className={cn(
        "mt-1 type-body text-muted-foreground",
        search.status === "running" && "animate-pulse [animation-duration:2.4s]",
      )}
    >
      {text}
    </p>
  )
}

/** Where the copies will be while Soulseek answers: rows in their shape. */
function Waiting() {
  return <SkeletonRows count={6} art="large" />
}
