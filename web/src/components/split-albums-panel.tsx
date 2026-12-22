import { useQuery, useQueryClient } from "@tanstack/react-query"
import { ArrowRight, ChevronDown, LoaderCircle, RefreshCw } from "lucide-react"
import { useState } from "react"

import { Cover } from "@/components/cover"
import { AlbumLink, CheckFailed, CheckingLine, StaleCheck } from "@/components/library-check-state"
import { Button } from "@/components/ui/button"
import { errorText, toApiError } from "@/lib/api"
import type { AlbumTag, LibrarySplits, SplitFinding, SplitFixed } from "@/lib/api.generated"
import { useArtwork } from "@/lib/artwork"
import { plural } from "@/lib/format"
import { checkPhase, pollWhileChecking } from "@/lib/library-checks"
import { useOptimisticStart, useStarts } from "@/lib/optimistic"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"

const KEY = ["library", "splits"] as const

export const TAG_NAME: Record<AlbumTag, string> = {
  album: "Album",
  "album-artist": "Album artist",
  "album-artist-sort": "Album artist sort",
  date: "Date",
  "release-date": "Release date",
  "original-date": "Original date",
  year: "Year",
  "release-id": "Release id",
  "release-group-id": "Release group id",
  "release-artist-id": "Album artist id",
  "release-type": "Release type",
  version: "Edition",
  label: "Label",
  catalog: "Catalogue number",
  "disc-total": "Discs",
  advisory: "Explicit",
}

const BLOCKED: Record<NonNullable<SplitFinding["blocked"]>, string> = {
  "other-album": "Another album's tracks are in here. Library check sorts it.",
  copies: "Some tracks are here twice. Duplicates sorts it.",
  "too-big": "Too many tracks to fix at once.",
}

async function post<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1/library/splits${path}`, {
    method: "POST",
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<T>
}

function useSplits() {
  return useQuery({
    queryKey: KEY,
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/v1/library/splits", { signal })
      if (!res.ok) throw await toApiError(res)
      const data = (await res.json()) as Partial<LibrarySplits> | null
      // A list the server left out reads as empty, so the page never throws on it.
      return { checked_at: null, checking: false, ...data, findings: Array.isArray(data?.findings) ? data.findings : [] } as LibrarySplits
    },
    // The server checks in the background and says `library` when it's done.
    staleTime: 5 * 60_000,
    refetchOnWindowFocus: false,
    refetchInterval: pollWhileChecking,
    retry: false,
  })
}

const listTags = (tags: AlbumTag[]) => tags.map((t) => TAG_NAME[t]).join(", ")
const values = (v: string[]) => (v.length ? v.join("; ") : "none")

/** Albums Navidrome shows as several, and the tags that make one again. */
export function SplitAlbumsPanel() {
  const splits = useSplits()
  const client = useQueryClient()
  const me = useMe()
  const [rechecking, setRechecking] = useState(false)
  const fix = useOptimisticStart<SplitFinding, SplitFixed, LibrarySplits>({
    queryKey: [...KEY],
    start: (finding) => post<SplitFixed>("/fix", { id: finding.id, confirm: true }),
    show: () => (data) => data,
    key: (finding) => finding.id,
    label: (finding) => finding.album,
    quiet: true,
    alsoRefresh: [{ queryKey: ["library", "health"] }],
    onSuccess: (_, finding) => toast(`${finding.album} is one album again. Undo is under Recent changes.`),
  })
  const starts = useStarts<LibrarySplits>([...KEY])

  const recheck = async () => {
    setRechecking(true)
    try {
      client.setQueryData(KEY, await post<LibrarySplits>("/check"))
    } catch (e) {
      toast(errorText(e), "error")
    } finally {
      setRechecking(false)
    }
  }

  const phase = splits.data ? checkPhase(splits.data) : null
  if (splits.isPending || phase?.kind === "checking") {
    return <CheckingLine label="Reading every album" progress={phase?.kind === "checking" ? phase.progress : null} />
  }
  if (splits.isError) return <CheckFailed reason={errorText(splits.error)} onRetry={() => void splits.refetch()} />
  if (phase?.kind === "failed") return <CheckFailed reason={phase.reason} onRetry={() => void recheck()} />
  const { findings, checking } = splits.data
  const busy = checking || rechecking || splits.isFetching
  return (
    <div className="border-t">
      <div className="flex items-center gap-3 border-b py-3">
        <p className="min-w-0 flex-1 type-body">
          {findings.length ? plural(findings.length, "split album") : "No split albums"}
        </p>
        <Button variant="ghost" size="icon" aria-label="Check again" onClick={() => void recheck()} disabled={busy}>
          <RefreshCw className={cn(busy && "animate-spin")} />
        </Button>
      </div>
      <StaleCheck reason={phase?.kind === "ready" ? phase.failed : null} />
      {findings.length > 0 && (
        <ul className="divide-y border-b">
          {findings.map((finding) => {
            const start = starts.all.find((s) => s.key === finding.id)
            return (
              <SplitRow
                key={finding.id}
                finding={finding}
                admin={me.admin}
                fixing={start?.state === "starting"}
                failed={start?.state === "failed" ? (start.reason ?? "That didn't work.") : null}
                onFix={() => fix.mutate(finding)}
              />
            )
          })}
        </ul>
      )}
    </div>
  )
}

function SplitRow({
  finding,
  admin,
  fixing,
  failed,
  onFix,
}: {
  finding: SplitFinding
  admin: boolean
  fixing: boolean
  failed: string | null
  onFix: () => void
}) {
  const [open, setOpen] = useState(false)
  const art = useArtwork(finding.artist, finding.album)
  return (
    <li className="py-4">
      <div className="flex items-center gap-3">
        <AlbumLink artist={finding.artist} title={finding.album} className="shrink-0 rounded-lg">
          <Cover src={art.data?.thumb ?? null} alt={finding.album} className="size-12 rounded-lg" />
        </AlbumLink>
        <button type="button" className="min-w-0 flex-1 text-left" onClick={() => setOpen(!open)} aria-expanded={open}>
          <p className="truncate type-body font-medium">{finding.album}</p>
          <p className="truncate type-footnote text-muted-foreground">
            {finding.artist}, shows as {finding.pieces}
          </p>
          <p className="truncate type-footnote">{listTags(finding.differs)}</p>
        </button>
        <ChevronDown
          className={cn("size-4 shrink-0 text-muted-foreground transition-transform", open && "rotate-180")}
          aria-hidden
        />
        {admin && !finding.blocked && (
          <Button variant="outline" size="sm" onClick={onFix} disabled={fixing}>
            {fixing && <LoaderCircle className="animate-spin" />}
            {fixing ? "Fixing" : "Fix"}
          </Button>
        )}
      </div>
      {failed && <p className="mt-2 type-footnote text-destructive">{failed}</p>}
      {finding.blocked && <p className="mt-2 type-footnote text-muted-foreground">{BLOCKED[finding.blocked]}</p>}
      {open && (
        <ul className="mt-3 space-y-3 type-footnote">
          {finding.changes.map((file) => (
            <li key={file.file} className="min-w-0">
              <p className="truncate font-medium" title={file.file}>
                {file.file.split("/").at(-1)}
              </p>
              <ul className="mt-0.5 space-y-0.5">
                {file.changes.map((change) => (
                  <li key={change.tag} className="flex min-w-0 flex-wrap gap-x-2">
                    <span className="text-muted-foreground">{TAG_NAME[change.tag]}</span>
                    <s className="truncate text-muted-foreground">{values(change.from)}</s>
                    <ArrowRight className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                    <span className="truncate text-q-lossless">{values(change.to)}</span>
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ul>
      )}
    </li>
  )
}
