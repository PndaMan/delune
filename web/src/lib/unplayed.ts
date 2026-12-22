import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query"

import { errorText, toApiError } from "@/lib/api"
import type { TrashRestored, UnplayedAlbum, UnplayedAlbums, UnplayedRemoved } from "@/lib/api.generated"
import { runJob } from "@/lib/library-jobs"
import { type Removal, useRemoval } from "@/lib/removal"
import { toast } from "@/lib/toast"

/** Albums nobody has played, biggest first: everyone's for people who may delete, else your own. */
export const UNPLAYED_KEY = ["library", "unplayed"]
const STORAGE_KEY = ["library", "storage"]

async function call<T>(method: string, path: string, signal?: AbortSignal): Promise<T> {
  const res = await fetch(`/api/v1${path}`, { method, signal, headers: { accept: "application/json" } })
  if (!res.ok) throw await toApiError(res)
  return (await res.json()) as T
}

export type UnplayedApi = {
  remove: (id: string) => Promise<UnplayedRemoved>
  undo: (batch: string) => Promise<TrashRestored>
}

export const unplayedApi: UnplayedApi & { list: (signal?: AbortSignal) => Promise<UnplayedAlbums> } = {
  list: async (signal) => readUnplayed(await call<unknown>("GET", "/library/unplayed", signal)),
  // Both run as jobs on the server; these wait for the job and answer as the old endpoints did.
  remove: async (id) => ({
    batch: (await runJob("DELETE", `/library/unplayed/${encodeURIComponent(id)}`)).batch ?? "",
  }),
  undo: async (batch) => ({ left: (await runJob("POST", `/library/unplayed/undo/${encodeURIComponent(batch)}`)).left }),
}

/** What the server sent, read so a missing list or a broken album is left out instead of crashing the page. */
export function readUnplayed(raw: unknown): UnplayedAlbums {
  const value = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {}
  const albums = Array.isArray(value.albums) ? (value.albums as UnplayedAlbum[]) : []
  return {
    albums: albums.filter((a) => a && typeof a.id === "string" && typeof a.folder === "string" && typeof a.bytes === "number"),
    measured_at: typeof value.measured_at === "number" ? value.measured_at : 0,
  }
}

export function useUnplayed() {
  return useQuery({
    queryKey: UNPLAYED_KEY,
    queryFn: ({ signal }) => unplayedApi.list(signal),
    // The server keeps its last look and looks again in the background.
    staleTime: 5 * 60_000,
    retry: false,
  })
}

const bySize = (a: UnplayedAlbum, b: UnplayedAlbum) => b.bytes - a.bytes || a.folder.localeCompare(b.folder)

export const withoutAlbum = (data: UnplayedAlbums, album: UnplayedAlbum): UnplayedAlbums => ({
  ...data,
  albums: data.albums.filter((a) => a.id !== album.id),
})

export const withAlbum = (data: UnplayedAlbums, album: UnplayedAlbum): UnplayedAlbums => ({
  ...data,
  albums: [...data.albums.filter((a) => a.id !== album.id), album].sort(bySize),
})

/** Moving an album to the trash: the row goes at once, and `removed` hears which batch undoes it. */
export function unplayedRemoval(
  api: UnplayedApi,
  removed: (album: UnplayedAlbum, batch: string) => void,
): Removal<UnplayedAlbum, UnplayedAlbums> {
  return {
    queryKey: UNPLAYED_KEY,
    remove: async (album) => removed(album, (await api.remove(album.id)).batch),
    drop: withoutAlbum,
    alsoRefresh: [STORAGE_KEY],
  }
}

/** Put a removed album back: the row returns at once, and leaves again with the reason if that fails. */
export async function undoRemoval(
  client: QueryClient,
  album: UnplayedAlbum,
  batch: string,
  api: UnplayedApi = unplayedApi,
  failed: (reason: string) => void = (reason) => toast(reason, "error"),
) {
  const put = (change: (data: UnplayedAlbums, album: UnplayedAlbum) => UnplayedAlbums) =>
    client.setQueryData<UnplayedAlbums>(UNPLAYED_KEY, (data) => (data ? change(data, album) : data))
  await client.cancelQueries({ queryKey: UNPLAYED_KEY })
  put(withAlbum)
  try {
    await api.undo(batch)
  } catch (error) {
    put(withoutAlbum)
    failed(errorText(error))
  }
  for (const key of [UNPLAYED_KEY, STORAGE_KEY]) void client.invalidateQueries({ queryKey: key })
}

export function useRemoveUnplayed() {
  const client = useQueryClient()
  return useRemoval(
    unplayedRemoval(unplayedApi, (album, batch) =>
      toast(`Moved ${album.album} to the trash`, "info", {
        label: "Undo",
        run: () => void undoRemoval(client, album, batch),
      }),
    ),
  )
}
