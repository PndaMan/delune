import { createRootRoute, createRoute, createRouter, lazyRouteComponent, redirect } from "@tanstack/react-router"

import { AppShell } from "@/components/app-shell"
import { NotFound } from "@/components/not-found"
import { RouteError } from "@/components/route-error"
import { trackBack } from "@/lib/back"
import { pickParam } from "@/lib/explore-links"
import { HISTORY_FILTERS, type HistoryFilter } from "@/lib/history-filters"
import { movedSection } from "@/lib/settings-outline"
import { SearchPage } from "@/pages/search-page"

// Search is the front page, so it ships with the app; every other page loads when
// it's first opened (or hovered, with `defaultPreload: "intent"`).

// `?wishlist` opens the wishlist over whichever page you're on, as the iPhone's sheet does.
const rootRoute = createRootRoute({
  validateSearch: (search: Record<string, unknown>): { wishlist?: boolean } =>
    search.wishlist === true || search.wishlist === "true" ? { wishlist: true } : {},
  component: AppShell,
})

const searchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  // `?q=` makes a search shareable.
  // `?purchases` opens what you've bought on Bandcamp. `?exact` searches without fixing typos.
  // `?copy=<id>` is one person's copy, pushed over the results (`&song=<path>`: one song of it).
  validateSearch: (
    search: Record<string, unknown>,
  ): { q?: string; exact?: boolean; purchases?: boolean; copy?: string; song?: string } => {
    const q = typeof search.q === "string" ? search.q.trim() : ""
    const flag = (value: unknown) => value === true || value === "true"
    const text = (value: unknown) => (q && typeof value === "string" && value ? value : undefined)
    const copy = text(search.copy)
    const song = copy ? text(search.song) : undefined
    return {
      ...(q ? { q } : {}),
      ...(q && flag(search.exact) ? { exact: true } : {}),
      ...(copy ? { copy } : {}),
      ...(song ? { song } : {}),
      ...(flag(search.purchases) ? { purchases: true } : {}),
    }
  },
  component: SearchPage,
})

const downloadsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/downloads",
  // `?requests` (a request's notification) scrolls to Requests and focuses it.
  validateSearch: (search: Record<string, unknown>): { requests?: boolean } =>
    search.requests === true || search.requests === "true" ? { requests: true } : {},
  component: lazyRouteComponent(() => import("@/pages/downloads-page"), "DownloadsPage"),
})
const reviewRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/review",
  component: lazyRouteComponent(() => import("@/pages/review-page"), "ReviewPage"),
})
const statsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/stats",
  component: lazyRouteComponent(() => import("@/pages/stats-page"), "StatsPage"),
})
const radarRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/radar",
  component: lazyRouteComponent(() => import("@/pages/radar-page"), "RadarPage"),
})
// Notifications link to Explore; on the web its new releases and concerts are on the home screen.
// `/explore?pick=<id>` (a new-release alert's Get) opens that album, where Get is.
const exploreRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/explore",
  validateSearch: (search: Record<string, unknown>): { pick?: string } => {
    const pick = pickParam(search.pick)
    return pick ? { pick } : {}
  },
  beforeLoad: ({ search }) => {
    if (!search.pick) throw redirect({ to: "/" })
  },
  component: lazyRouteComponent(() => import("@/pages/route-views"), "ExplorePick"),
})
const shelfRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/shelf/$id",
  // `?title=` is the shelf's name from the row that opened it, for its title and back.
  validateSearch: (search: Record<string, unknown>): { title?: string } =>
    typeof search.title === "string" && search.title ? { title: search.title } : {},
  component: lazyRouteComponent(() => import("@/pages/shelf-page"), "ShelfPage"),
})
const artistRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/artist/$name",
  component: lazyRouteComponent(() => import("@/pages/route-views"), "Artist"),
})


const albumRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/album/$artist/$title",
  component: lazyRouteComponent(() => import("@/pages/route-views"), "Album"),
})


const songRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/song/$artist/$title",
  // `?album=` names the album it's from; `?secs=` its length, which picks the right words.
  validateSearch: (search: Record<string, unknown>): { album?: string; secs?: number } => {
    const secs = Number(search.secs)
    return {
      ...(typeof search.album === "string" && search.album ? { album: search.album } : {}),
      ...(Number.isFinite(secs) && secs > 0 ? { secs } : {}),
    }
  },
  component: lazyRouteComponent(() => import("@/pages/route-views"), "Song"),
})


const shareRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/share",
  component: lazyRouteComponent(() => import("@/pages/music-pages"), "SharePage"),
})

const diaryRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/diary",
  component: lazyRouteComponent(() => import("@/pages/diary-page"), "DiaryPage"),
})
const diaryAlbumRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/diary/$albumId",
  component: lazyRouteComponent(() => import("@/pages/diary-route"), "DiaryAlbum"),
})

const playlistsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/playlists",
  component: lazyRouteComponent(() => import("@/pages/playlists-page"), "PlaylistsPage"),
})
const playlistRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/playlists/$id",
  component: lazyRouteComponent(() => import("@/pages/playlist-route"), "Playlist"),
})
const playlistMissingRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/playlists/$id/missing",
  component: lazyRouteComponent(() => import("@/pages/playlist-route"), "PlaylistMissing"),
})

const historyRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/history",
  // `?show=` the filter and `?who=` whose history, so back and a shared link keep them.
  validateSearch: (search: Record<string, unknown>): { show?: HistoryFilter; who?: string } => ({
    ...(HISTORY_FILTERS.includes(search.show as HistoryFilter) && search.show !== "all"
      ? { show: search.show as HistoryFilter }
      : {}),
    ...(typeof search.who === "string" && search.who ? { who: search.who } : {}),
  }),
  component: lazyRouteComponent(() => import("@/pages/history-page"), "HistoryPage"),
})
const settingsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings",
  component: lazyRouteComponent(() => import("@/pages/route-views"), "Settings"),
})
// Profile lives under the avatar; `/profile` links land on it.
const profileRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/profile",
  beforeLoad: () => {
    throw redirect({ to: "/settings" })
  },
})
const settingsSectionRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/settings/$section",
  // A group that moved (`/settings/bandcamp`, `/settings/tidy`) redirects to where it lives now.
  beforeLoad: ({ params }) => {
    const moved = movedSection(params.section)
    if (moved) throw redirect({ to: "/settings/$section", params: { section: moved }, replace: true })
  },
  component: lazyRouteComponent(() => import("@/pages/route-views"), "SettingsSection"),
})


const soulseekRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/soulseek",
  component: lazyRouteComponent(() => import("@/pages/soulseek-page"), "SoulseekLayout"),
})
const peopleRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/",
  component: lazyRouteComponent(() => import("@/pages/soulseek-page"), "PeopleTab"),
})
const userRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/users/$username",
  // `?copy=<folder>` is one of their shared albums, pushed over their shares.
  validateSearch: (search: Record<string, unknown>): { copy?: string } =>
    typeof search.copy === "string" && search.copy ? { copy: search.copy } : {},
  component: lazyRouteComponent(() => import("@/pages/user-page"), "UserPage"),
})
const messagesRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/messages",
  component: lazyRouteComponent(() => import("@/pages/messages-page"), "MessagesPage"),
})
const conversationRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/messages/$username",
  component: lazyRouteComponent(() => import("@/pages/messages-page"), "MessagesPage"),
})
const roomsRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/rooms",
  component: lazyRouteComponent(() => import("@/pages/rooms-page"), "RoomsPage"),
})
const roomRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/rooms/$room",
  component: lazyRouteComponent(() => import("@/pages/rooms-page"), "RoomsPage"),
})
const uploadsRoute = createRoute({
  getParentRoute: () => soulseekRoute,
  path: "/uploads",
  component: lazyRouteComponent(() => import("@/pages/uploads-page"), "UploadsPage"),
})

const routeTree = rootRoute.addChildren([
  searchRoute,
  downloadsRoute,
  reviewRoute,
  statsRoute,
  radarRoute,
  exploreRoute,
  shelfRoute,
  soulseekRoute.addChildren([
    peopleRoute,
    userRoute,
    messagesRoute,
    conversationRoute,
    roomsRoute,
    roomRoute,
    uploadsRoute,
  ]),
  artistRoute,
  albumRoute,
  songRoute,
  shareRoute,
  playlistsRoute,
  playlistRoute,
  playlistMissingRoute,
  diaryRoute,
  diaryAlbumRoute,
  historyRoute,
  settingsRoute,
  settingsSectionRoute,
  profileRoute,
])

export const router = createRouter({
  routeTree,
  defaultPreload: "intent",
  scrollRestoration: true,
  // A page that throws keeps the shell and offers Try again, instead of a blank screen.
  defaultErrorComponent: RouteError,
  // An address that isn't a page, inside the shell; pages someone lacks show the same.
  defaultNotFoundComponent: NotFound,
})

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router
  }
}

// Every pushed page's back button names the page it was opened from.
trackBack(router.history as never)
