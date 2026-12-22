import { useState } from "react"

import { AlbumLink } from "@/components/library-check-state"
import { ConfirmStrip } from "@/components/confirm-strip"
import { Cover } from "@/components/cover"
import { Button } from "@/components/ui/button"
import { errorText } from "@/lib/api"
import type { UnplayedAlbum } from "@/lib/api.generated"
import { formatBytes } from "@/lib/format"
import { useRemoveUnplayed, useUnplayed } from "@/lib/unplayed"

const added = (at: number | null) =>
  at == null ? null : new Date(at * 1000).toLocaleDateString(undefined, { month: "short", year: "numeric" })

/** Albums nobody has played, biggest first, each one tap (and a yes) from the trash. */
export function UnplayedPanel() {
  const unplayed = useUnplayed()
  const remove = useRemoveUnplayed()
  const [asking, setAsking] = useState<string | null>(null)

  if (unplayed.isError) return <p className="type-detail text-destructive">{errorText(unplayed.error)}</p>
  if (!unplayed.data) return <div className="h-40 animate-pulse rounded-xl bg-muted/50" />
  const albums = unplayed.data.albums
  if (albums.length === 0) return <p className="py-3 type-body text-muted-foreground">Everything gets played</p>
  return (
    <ul className="divide-y border-y">
      {albums.map((album) => (
        <Row
          key={album.id}
          album={album}
          asking={asking === album.id}
          onAsk={() => setAsking(album.id)}
          onCancel={() => setAsking(null)}
          onRemove={() => {
            setAsking(null)
            remove.mutate(album)
          }}
        />
      ))}
    </ul>
  )
}

function Row({
  album,
  asking,
  onAsk,
  onCancel,
  onRemove,
}: {
  album: UnplayedAlbum
  asking: boolean
  onAsk: () => void
  onCancel: () => void
  onRemove: () => void
}) {
  const when = added(album.added_at)
  return (
    <li>
      <div className="flex items-center gap-3 px-1 py-2.5" title={album.folder}>
        <Cover src={album.cover} alt="" className="size-12 rounded-lg" />
        <AlbumLink artist={album.artist} title={album.album} className="min-w-0 flex-1">
          <span className="block truncate type-body">{album.album}</span>
          <span className="block truncate type-footnote text-muted-foreground">
            {when ? `${album.artist}, added ${when}` : album.artist}
          </span>
        </AlbumLink>
        <span className="type-detail text-muted-foreground tabular-nums">{formatBytes(album.bytes)}</span>
        <Button variant="ghost" size="sm" onClick={onAsk} disabled={asking}>
          Remove
        </Button>
      </div>
      {asking && (
        <ConfirmStrip
          question={`Move ${album.album} to the trash?`}
          action="Remove"
          onCancel={onCancel}
          onConfirm={onRemove}
        />
      )}
    </li>
  )
}
