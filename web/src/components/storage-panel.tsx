import { useQuery } from "@tanstack/react-query"

import { EmptyLine } from "@/components/empty-state"
import { AlbumLink } from "@/components/library-check-state"
import { Avatar } from "@/components/profile-menu"
import { api, toApiError } from "@/lib/api"
import { avatarUrl } from "@/lib/appearance"
import { formatBytes, plural } from "@/lib/format"
import { firstName } from "@/lib/roles"
import { SkeletonRows } from "@/components/ui/skeleton"
import { SaveError } from "@/components/save-state"
import { errorText } from "@/lib/api"
import { readLibraryStorage } from "@/lib/library-reads"

export function useLibraryStorage() {
  return useQuery({
    queryKey: ["library", "storage"],
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/v1/library/storage", { signal })
      if (!res.ok) throw await toApiError(res)
      return readLibraryStorage(await res.json())
    },
    staleTime: 5 * 60_000,
    retry: false,
  })
}

/** One person's share of the library, as a plain row. */
export function StorageRow({ username }: { username: string }) {
  const storage = useLibraryStorage()
  const row = storage.data?.people.find((p) => p.username === username)
  if (!storage.data) return null
  return (
    <div className="flex items-center gap-4 py-3">
      <span className="min-w-0 flex-1 type-body">Storage</span>
      <span className="type-detail text-muted-foreground tabular-nums">
        {row && row.bytes > 0 ? `${formatBytes(row.bytes)}, ${plural(row.albums, "album")}` : "Nothing yet"}
      </span>
    </div>
  )
}

/** A plain bar: `parts` side by side, out of `whole`. */
export function Bar({ parts, whole }: { parts: { bytes: number; className: string }[]; whole: number }) {
  return (
    <div className="flex h-2 overflow-hidden rounded-full bg-muted" aria-hidden>
      {parts.map((part, i) => (
        <div
          key={i}
          className={part.className}
          style={{ width: `${whole > 0 ? Math.min(100, (part.bytes / whole) * 100) : 0}%` }}
        />
      ))}
    </div>
  )
}

/** The disk, each person's share of the library, the biggest albums and the ones nobody plays. */
export function StoragePanel() {
  const storage = useLibraryStorage()
  const people = useQuery({ queryKey: ["people"], queryFn: ({ signal }) => api.people(signal) })
  if (storage.isError) return <SaveError error={errorText(storage.error)} retry={() => void storage.refetch()} />
  if (!storage.data) return <SkeletonRows count={4} art="avatar" />
  const data = storage.data
  if (data.library_bytes == null && data.people.length === 0 && data.biggest.length === 0) {
    return <EmptyLine>Nothing measured yet</EmptyLine>
  }
  const person = (username: string) => people.data?.people.find((p) => p.username === username)
  const library = data.library_bytes ?? Math.max(0, ...data.people.map((p) => p.bytes))
  const disk = data.disk_bytes
  const free = data.disk_free_bytes
  return (
    <div>
      {data.library_bytes != null && (
        <p className="flex items-baseline gap-2">
          <span className="type-display leading-none tabular-nums">{formatBytes(data.library_bytes)}</span>
          {disk != null && <span className="type-body text-muted-foreground">of {formatBytes(disk)}</span>}
        </p>
      )}
      {data.library_bytes != null && disk != null && free != null && (
        <div className="mt-3">
          <Bar
            whole={disk}
            parts={[
              { bytes: data.library_bytes, className: "bg-foreground" },
              { bytes: Math.max(0, disk - free - data.library_bytes), className: "bg-muted-foreground/40" },
            ]}
          />
          <p className="mt-1 text-right type-footnote text-muted-foreground tabular-nums">{formatBytes(free)} free</p>
        </div>
      )}
      <ul className="mt-4 divide-y border-y">
        {data.people.map((row) => {
          const p = person(row.username)
          const name = p ? firstName(p) : row.username
          return (
            <li key={row.username} className="flex items-center gap-3 py-3">
              <Avatar name={name} src={p ? avatarUrl(p.username, p.avatar) : null} className="size-8 type-footnote" />
              <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-3">
                  <span className="min-w-0 flex-1 truncate type-body">{name}</span>
                  <span className="type-detail text-muted-foreground tabular-nums">{formatBytes(row.bytes)}</span>
                </span>
                <span className="mt-1 block">
                  <Bar whole={library} parts={[{ bytes: row.bytes, className: "bg-muted-foreground" }]} />
                </span>
              </span>
            </li>
          )
        })}
      </ul>
      {data.biggest.length > 0 && (
        <>
          <h4 className="mt-6 mb-1 type-detail font-semibold">Biggest</h4>
          <ul className="divide-y border-y">
            {data.biggest.map((album) => (
              <li key={album.folder} className="flex items-center gap-3 py-3" title={album.folder}>
                <AlbumLink artist={album.artist} title={album.album} className="min-w-0 flex-1">
                  <span className="block truncate type-body">{album.album}</span>
                  <span className="block truncate type-footnote text-muted-foreground">{album.artist}</span>
                </AlbumLink>
                <span className="type-detail text-muted-foreground tabular-nums">{formatBytes(album.bytes)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  )
}
