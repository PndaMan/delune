import { getRouteApi, useNavigate } from "@tanstack/react-router"
import { useEffect } from "react"

import { findPick } from "@/lib/explore-links"
import { useExplore } from "@/lib/watch"
import { ArtistPage } from "@/pages/artist-page"
import { AlbumPage, SongPage } from "@/pages/music-pages"
import { SettingsPage } from "@/pages/settings-page"
import { SkeletonTiles } from "@/components/ui/skeleton"

// Pages that read their route's params, loaded with their route (see router.tsx).

const artistRoute = getRouteApi("/artist/$name")
export function Artist() {
  const { name } = artistRoute.useParams()
  return <ArtistPage name={name} />
}

const albumRoute = getRouteApi("/album/$artist/$title")
export function Album() {
  const { artist, title } = albumRoute.useParams()
  return <AlbumPage artist={artist === "-" ? null : artist} title={title} />
}

const exploreRoute = getRouteApi("/explore")
/** `/explore?pick=<id>`: the pick's album page, where Get is; home when it's no longer in your Explore. */
export function ExplorePick() {
  const { pick } = exploreRoute.useSearch()
  const explore = useExplore()
  const navigate = useNavigate()
  const settled = explore.isError || explore.data !== undefined
  useEffect(() => {
    if (!settled) return
    const found = pick && explore.data ? findPick(explore.data, pick) : null
    if (found) {
      void navigate({
        to: "/album/$artist/$title",
        params: { artist: found.artist.trim() || "-", title: found.album },
        replace: true,
      })
    } else {
      void navigate({ to: "/", replace: true })
    }
  }, [settled, pick, explore.data, navigate])
  return <SkeletonTiles count={4} className="mx-auto mt-10 w-full max-w-[760px] px-page" />
}

const songRoute = getRouteApi("/song/$artist/$title")
export function Song() {
  const { artist, title } = songRoute.useParams()
  const { album } = songRoute.useSearch()
  return <SongPage artist={artist === "-" ? null : artist} title={title} album={album ?? null} />
}

export function Settings() {
  return <SettingsPage />
}

const sectionRoute = getRouteApi("/settings/$section")
export function SettingsSection() {
  const { section } = sectionRoute.useParams()
  return <SettingsPage section={section} />
}
