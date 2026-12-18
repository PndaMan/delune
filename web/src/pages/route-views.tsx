import { getRouteApi } from "@tanstack/react-router"

import { ArtistPage } from "@/pages/artist-page"
import { AlbumPage, SongPage } from "@/pages/music-pages"
import { SettingsPage } from "@/pages/settings-page"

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
