import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { ArrowRight, ImageOff, LoaderCircle, RefreshCw } from "lucide-react"
import { useState } from "react"

import { Cover } from "@/components/cover"
import { AlbumLink, CheckFailed, CheckingLine, StaleCheck } from "@/components/library-check-state"
import { Button } from "@/components/ui/button"
import { errorText, toApiError } from "@/lib/api"
import type { LibraryTags, TagChange, TagFinding, TagFixed } from "@/lib/api.generated"
import { plural } from "@/lib/format"
import { checkPhase, pollWhileChecking } from "@/lib/library-checks"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"

const FIELD: Record<TagChange["field"], string> = { year: "Year", "album-artist": "Album artist", title: "Title" }

function useLibraryTags() {
  return useQuery({
    queryKey: ["library", "tags"],
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/v1/library/tags", { signal })
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as LibraryTags
    },
    // Reads every album's tags and asks Deezer: only when asked.
    staleTime: 5 * 60_000,
    refetchOnWindowFocus: false,
    refetchInterval: pollWhileChecking,
    retry: false,
  })
}

async function fixOne(id: string): Promise<TagFixed> {
  const res = await fetch("/api/v1/library/tags/fix", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id }),
  })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<TagFixed>
}

/** Albums with missing or wrong tags or covers, each fix shown before it's made. */
export function LibraryTagsPanel() {
  const tags = useLibraryTags()
  const client = useQueryClient()
  const [confirmAll, setConfirmAll] = useState(false)
  const refresh = () => {
    void client.invalidateQueries({ queryKey: ["library", "tags"] })
    void client.invalidateQueries({ queryKey: ["library", "health"] })
  }
  const all = useMutation({
    mutationFn: async (findings: TagFinding[]) => {
      let done = 0
      for (const finding of findings) {
        await fixOne(finding.id)
        done += 1
      }
      return done
    },
    onSuccess: (done) => toast(`Fixed ${plural(done, "album")}. Undo is under Recent changes.`),
    onError: (e) => toast(errorText(e), "error"),
    onSettled: refresh,
  })

  const recheck = useMutation({
    mutationFn: async () => {
      const res = await fetch("/api/v1/library/tags/check", { method: "POST" })
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as LibraryTags
    },
    onSuccess: (data) => client.setQueryData(["library", "tags"], data),
    onError: (e) => toast(errorText(e), "error"),
  })

  const phase = tags.data ? checkPhase(tags.data) : null
  if (tags.isPending || phase?.kind === "checking") {
    return <CheckingLine label="Reading tags" progress={phase?.kind === "checking" ? phase.progress : null} />
  }
  if (tags.isError) return <CheckFailed reason={errorText(tags.error)} onRetry={() => void tags.refetch()} />
  if (phase?.kind === "failed") return <CheckFailed reason={phase.reason} onRetry={() => recheck.mutate()} />
  const findings = tags.data.findings
  return (
    <div className="border-t">
      <div className="flex items-center gap-3 border-b px-1 py-3">
        <p className="min-w-0 flex-1 type-body">
          {findings.length ? plural(findings.length, "album") : "Nothing to fix"}
        </p>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Check again"
          onClick={() => recheck.mutate()}
          disabled={tags.isFetching || all.isPending || recheck.isPending || tags.data.checking}
        >
          <RefreshCw className={cn((tags.isFetching || recheck.isPending || tags.data.checking) && "animate-spin")} />
        </Button>
        {findings.length > 1 && (
          <Button
            variant={confirmAll ? "default" : "outline"}
            disabled={all.isPending}
            onClick={() => {
              if (!confirmAll) {
                setConfirmAll(true)
                window.setTimeout(() => setConfirmAll(false), 4000)
                return
              }
              setConfirmAll(false)
              all.mutate(findings)
            }}
          >
            {all.isPending && <LoaderCircle className="animate-spin" />}
            {confirmAll ? `Tap again: ${plural(findings.length, "album")}` : "Fix all"}
          </Button>
        )}
      </div>
      <StaleCheck reason={phase?.kind === "ready" ? phase.failed : null} />
      {findings.length > 0 && (
        <ul className="divide-y border-b">
          {findings.map((finding) => (
            <TagRow key={finding.id} finding={finding} onDone={refresh} busy={all.isPending} />
          ))}
        </ul>
      )}
    </div>
  )
}

function TagRow({ finding, onDone, busy }: { finding: TagFinding; onDone: () => void; busy: boolean }) {
  const fix = useMutation({
    mutationFn: () => fixOne(finding.id),
    onSuccess: () => toast(`Fixed ${finding.album}. Undo is under Recent changes.`),
    onError: (e) => toast(errorText(e), "error"),
    onSettled: onDone,
  })
  return (
    <li className="flex items-start gap-3 px-1 py-4">
      <div className="flex shrink-0 items-center gap-1.5">
        {finding.cover_problem === "missing" && (
          <>
            <span className="flex size-12 items-center justify-center rounded-lg bg-muted text-muted-foreground">
              <ImageOff className="size-5" />
            </span>
            <ArrowRight className="size-3.5 text-muted-foreground" />
          </>
        )}
        <Cover src={finding.cover} alt="" className="size-12 rounded-lg" />
      </div>
      <div className="min-w-0 flex-1">
        <AlbumLink artist={finding.artist} title={finding.album} className="block truncate type-body font-medium">
          {finding.album}
        </AlbumLink>
        <p className="truncate type-footnote text-muted-foreground">{finding.artist}</p>
        {finding.cover_problem === "small" && <p className="mt-1 type-footnote">Bigger cover</p>}
        {finding.changes.length > 0 && (
          <ul className="mt-1 space-y-0.5 type-footnote">
            {finding.changes.map((change) => (
              <li key={`${change.field}:${change.file ?? ""}`} className="flex min-w-0 flex-wrap gap-x-1.5">
                {change.field !== "title" && <span className="text-muted-foreground">{FIELD[change.field]}</span>}
                {change.from && <s className="truncate text-muted-foreground">{change.from}</s>}
                {change.from && <ArrowRight className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />}
                <span className="truncate text-q-lossless">{change.to}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
      <Button variant="outline" size="sm" onClick={() => fix.mutate()} disabled={fix.isPending || busy}>
        {fix.isPending && <LoaderCircle className="animate-spin" />}
        Fix
      </Button>
    </li>
  )
}
