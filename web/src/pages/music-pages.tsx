import { getRouteApi, useNavigate } from "@tanstack/react-router"
import { useEffect } from "react"

import { BackLink } from "@/components/back-link"
import { AlbumBody, SongBody, useMusicViews } from "@/components/music-views"
import { PageFrame } from "@/pages/placeholder-pages"

/**
 * Album and song pages. Every album row in the app opens one (pushed, like Apple
 * Music), so back returns to the row as it was, and each has a link to share.
 * Both bodies carry their own heading, so the page doesn't add a second one.
 */
function Sheet({ children }: { children: React.ReactNode }) {
  return (
    <div className="mx-auto w-full max-w-[860px] pb-10 sm:px-8 [&>.border-b]:border-transparent">
      <div className="px-page pt-2 sm:px-5 sm:pt-6">
        <BackLink parent={{ to: "/", label: "Search" }} />
      </div>
      {children}
    </div>
  )
}

export function AlbumPage({ artist, title }: { artist: string | null; title: string }) {
  const views = useMusicViews()
  return (
    <Sheet>
      <AlbumBody album={{ artist, title }} onTrack={views.openTrack} />
    </Sheet>
  )
}

const songRoute = getRouteApi("/song/$artist/$title")

export function SongPage({
  artist,
  title,
  album,
}: {
  artist: string | null
  title: string
  album: string | null
}) {
  // `?secs=`: the song's length, which picks the right words.
  const { secs: durationSecs } = songRoute.useSearch()
  return (
    <Sheet>
      <SongBody track={{ artist, title, album, durationSecs }} />
    </Sheet>
  )
}

/**
 * Where Android sends a link shared into delune: hand it to search, which
 * recognises Bandcamp, Spotify, Deezer and the rest.
 */
export function SharePage() {
  const navigate = useNavigate()
  // Once, after rendering: navigating while rendering runs twice and warns.
  useEffect(() => {
    const params = new URLSearchParams(window.location.search)
    const shared = [params.get("url"), params.get("text"), params.get("title")].find((value) => value?.trim())
    const link = shared?.match(/https?:\/\/\S+/)?.[0] ?? shared?.trim() ?? ""
    void navigate({ to: "/", search: link ? { q: link } : {}, replace: true })
  }, [navigate])
  return <PageFrame title="Opening">{null}</PageFrame>
}
