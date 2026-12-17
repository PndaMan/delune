import { getRouteApi } from "@tanstack/react-router"

import { PlaylistMissingPage, PlaylistPage } from "@/pages/playlists-page"

// Loaded with their routes (see router.tsx).
const playlistRoute = getRouteApi("/playlists/$id")
export function Playlist() {
  const { id } = playlistRoute.useParams()
  return <PlaylistPage key={id} id={id} />
}

const playlistMissingRoute = getRouteApi("/playlists/$id/missing")
export function PlaylistMissing() {
  const { id } = playlistMissingRoute.useParams()
  return <PlaylistMissingPage key={id} id={id} />
}
