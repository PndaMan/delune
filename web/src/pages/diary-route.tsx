import { getRouteApi } from "@tanstack/react-router"

import { DiaryAlbumPage } from "@/pages/diary-page"

// Loaded with its route (see router.tsx).
const diaryAlbumRoute = getRouteApi("/diary/$albumId")
export function DiaryAlbum() {
  const { albumId } = diaryAlbumRoute.useParams()
  return <DiaryAlbumPage albumId={albumId} />
}
