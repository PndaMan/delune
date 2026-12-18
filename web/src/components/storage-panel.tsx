import { useQuery } from "@tanstack/react-query"

import { Avatar } from "@/components/profile-menu"
import { api, toApiError } from "@/lib/api"
import type { LibraryStorage } from "@/lib/api.generated"
import { avatarUrl } from "@/lib/appearance"
import { formatBytes, plural } from "@/lib/format"
import { firstName } from "@/lib/roles"

export function useLibraryStorage() {
  return useQuery({
    queryKey: ["library", "storage"],
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/v1/library/storage", { signal })
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as LibraryStorage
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
    <div className="flex items-center gap-4 px-1 py-3">
      <span className="min-w-0 flex-1 text-[15px]">Storage</span>
      <span className="text-[14px] text-muted-foreground tabular-nums">
        {row && row.bytes > 0 ? `${formatBytes(row.bytes)}, ${plural(row.albums, "album")}` : "Nothing yet"}
      </span>
    </div>
  )
}

/** The whole library, each person's share, and the biggest albums. For people who manage others. */
export function StoragePanel() {
  const storage = useLibraryStorage()
  const people = useQuery({ queryKey: ["people"], queryFn: ({ signal }) => api.people(signal) })
  if (storage.isError) return <p className="text-[14px] text-destructive">{storage.error.message}</p>
  if (!storage.data) return <div className="h-40 animate-pulse rounded-xl bg-muted/50" />
  const data = storage.data
  const person = (username: string) => people.data?.people.find((p) => p.username === username)
  return (
    <div>
      {data.library_bytes != null && (
        <p className="flex items-baseline gap-2">
          <span className="type-title text-[34px] leading-none tabular-nums">{formatBytes(data.library_bytes)}</span>
          {data.disk_bytes != null && (
            <span className="text-[15px] text-muted-foreground">of {formatBytes(data.disk_bytes)}</span>
          )}
        </p>
      )}
      <ul className="mt-4 divide-y border-y">
        {data.people.map((row) => {
          const p = person(row.username)
          const name = p ? firstName(p) : row.username
          return (
            <li key={row.username} className="flex items-center gap-3 px-1 py-2.5">
              <Avatar name={name} src={p ? avatarUrl(p.username, p.avatar) : null} className="size-8 text-[13px]" />
              <span className="min-w-0 flex-1 truncate text-[15px]">{name}</span>
              <span className="text-[14px] text-muted-foreground tabular-nums">{formatBytes(row.bytes)}</span>
            </li>
          )
        })}
      </ul>
      {data.biggest.length > 0 && (
        <>
          <h4 className="mt-6 mb-1 text-[14px] font-semibold">Biggest</h4>
          <ul className="divide-y border-y">
            {data.biggest.map((album) => (
              <li key={album.folder} className="flex items-center gap-3 px-1 py-2.5" title={album.folder}>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[15px]">{album.album}</span>
                  <span className="block truncate text-[13px] text-muted-foreground">{album.artist}</span>
                </span>
                <span className="text-[14px] text-muted-foreground tabular-nums">{formatBytes(album.bytes)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  )
}
