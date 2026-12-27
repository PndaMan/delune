import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { AudioLines, Check, CircleCheck, Copy, Disc3, EyeOff, FolderInput, Layers, RefreshCw, TriangleAlert, Undo2 } from "lucide-react"
import { useState } from "react"

import { BestCopyButton } from "@/components/best-copy"
import { AlbumLink, CheckFailed, CheckingLine, StaleCheck } from "@/components/library-check-state"
import { Button } from "@/components/ui/button"
import { toApiError, errorText } from "@/lib/api"
import type { HealthFinding, LibraryJob, TrashBatch } from "@/lib/api.generated"
import { formatAgo, formatBytes, plural } from "@/lib/format"
import { checkPhase, pollWhileChecking } from "@/lib/library-checks"
import { tierOf } from "@/lib/quality"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"
import { Spinner } from "@/components/ui/spinner"
import { readLibraryHealth } from "@/lib/library-reads"
import { runJob } from "@/lib/library-jobs"

/** Kinds this panel lists: split and mixed albums are in Split albums now. */
const SHOWN: HealthFinding["kind"][] = ["duplicate-album", "duplicate-tracks", "mixed-quality"]

/** "Done" with Undo for a finished fix's batch. */
function doneToast(job: LibraryJob, undo: (batch: string) => void) {
  const batch = job.batch
  if (!batch) {
    toast(job.skipped ? "Changed since the check, so left alone" : "Nothing to change")
    return
  }
  toast(job.fixed > 1 ? `Tidied ${plural(job.fixed, "album")}` : "Done", "info", { label: "Undo", run: () => undo(batch) })
}

/** A fix that touches more files than this asks for a second tap. */
const CONFIRM_OVER = 20

async function call(method: string, path: string, body?: unknown) {
  const res = await fetch(`/api/v1${path}`, {
    method,
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!res.ok) throw await toApiError(res)
}

async function send<T>(path: string, body?: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, {
    method: "POST",
    headers: body ? { "Content-Type": "application/json" } : undefined,
    body: body ? JSON.stringify(body) : undefined,
  })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<T>
}

function useLibraryHealth() {
  return useQuery({
    queryKey: ["library", "health"],
    queryFn: async ({ signal }) => {
      const res = await fetch("/api/v1/library/health", { signal })
      if (!res.ok) throw await toApiError(res)
      return readLibraryHealth(await res.json())
    },
    // Checking reads every folder of the library; do it when asked, not on a timer.
    staleTime: 5 * 60_000,
    refetchOnWindowFocus: false,
    refetchInterval: pollWhileChecking,
    retry: false,
  })
}

const parts = (folder: string) => {
  const [artist, ...rest] = folder.split("/")
  // "USB (2025)" reads as "USB": the year is the folder's, not the album's name.
  return { artist, album: rest.join("/").replace(/\s*[([]\d{4}[)\]]$/, "") }
}

/** Albums and tracks held twice, mixed quality, and the trash fixes go to. */
export function LibraryHealthPanel() {
  const health = useLibraryHealth()
  const client = useQueryClient()
  const refresh = () => {
    void client.invalidateQueries({ queryKey: ["library", "health"] })
    void client.invalidateQueries({ queryKey: ["library", "splits"] })
  }
  const [confirmAll, setConfirmAll] = useState(false)
  const undo = useMutation({
    mutationFn: (batch: string) => runJob("POST", `/library/trash/${encodeURIComponent(batch)}/restore`),
    onSuccess: () => toast("Undone"),
    onError: (e) => toast(errorText(e), "error"),
    onSettled: refresh,
  })
  const fixAll = useMutation({
    mutationFn: (ids: string[]) => runJob("POST", "/library/health/fix-all", { ids, confirm: true }),
    onSuccess: (job) => doneToast(job, (batch) => undo.mutate(batch)),
    onError: (e) => toast(errorText(e), "error"),
    onSettled: refresh,
  })

  const recheck = useMutation({
    mutationFn: async () => readLibraryHealth(await send<unknown>("/library/health/check")),
    onSuccess: (data) => client.setQueryData(["library", "health"], data),
    onError: (e) => toast(errorText(e), "error"),
  })

  const phase = health.data ? checkPhase(health.data) : null
  if (health.isPending || phase?.kind === "checking") {
    // What the first check has found so far fills in under it, albums held twice first.
    const partial = (health.data?.partial ?? []).filter((f) => SHOWN.includes(f.kind))
    return (
      <div>
        <CheckingLine label="Looking through your library" progress={phase?.kind === "checking" ? phase.progress : null} />
        {partial.length > 0 && (
          <ul className="divide-y border-b opacity-80">
            {partial.map((finding) => (
              <FindingRow key={finding.id} finding={finding} onDone={refresh} onUndo={(b) => undo.mutate(b)} preview />
            ))}
          </ul>
        )}
      </div>
    )
  }
  if (health.isError) return <CheckFailed reason={errorText(health.error)} onRetry={() => void health.refetch()} />
  if (phase?.kind === "failed") return <CheckFailed reason={phase.reason} onRetry={() => recheck.mutate()} />

  const data = health.data
  const findings = data.findings.filter((f) => SHOWN.includes(f.kind))
  const fixable = findings.filter((f) => f.kind !== "mixed-quality")
  const tidy = findings.length === 0
  const tidyAll = () => {
    if (!confirmAll) {
      setConfirmAll(true)
      window.setTimeout(() => setConfirmAll(false), 4000)
      return
    }
    setConfirmAll(false)
    fixAll.mutate(fixable.map((f) => f.id))
  }
  return (
    <div>
      <div className="flex items-center gap-3 border-y px-1 py-3" title={`${plural(data.albums, "album")}, ${plural(data.tracks, "track")}`}>
        {tidy ? (
          <CircleCheck className="size-5 shrink-0 text-q-lossless" />
        ) : (
          <TriangleAlert className="size-5 shrink-0 text-warning" />
        )}
        <p className="min-w-0 flex-1 type-body">{tidy ? "Tidy" : `${plural(findings.length, "thing")} to tidy`}</p>
        {fixable.length > 1 && (
          <Button variant={confirmAll ? "default" : "outline"} size="sm" onClick={tidyAll} disabled={fixAll.isPending}>
            {fixAll.isPending && <Spinner />}
            {fixAll.isPending ? "Tidying" : confirmAll ? `Tap again: ${fixable.length}` : `Tidy all (${fixable.length})`}
          </Button>
        )}
        <Button
          variant="ghost"
          size="icon"
          onClick={() => recheck.mutate()}
          disabled={health.isFetching || recheck.isPending || data.checking}
          aria-label="Check again"
        >
          <Spinner icon={RefreshCw} spinning={health.isFetching || recheck.isPending || data.checking} />
        </Button>
      </div>

      <StaleCheck reason={phase?.kind === "ready" ? phase.failed : null} />

      {!tidy && (
        <ul className="divide-y border-b">
          {findings.map((finding) => (
            <FindingRow
              key={finding.id}
              finding={finding}
              onDone={refresh}
              onUndo={(b) => undo.mutate(b)}
              fixing={fixAll.isPending && fixable.includes(finding)}
            />
          ))}
        </ul>
      )}

      <p
        className="border-b px-1 py-3 type-footnote text-muted-foreground"
        title="In .delune-trash in your music folder, which Navidrome doesn't show"
      >
        Fixes go to the trash for {plural(data.trash_days, "day")}.
      </p>

      {data.ignored > 0 && <IgnoredNote count={data.ignored} onDone={refresh} />}

      <TrashList batches={data.trash} onUndo={(id) => undo.mutate(id)} busy={undo.isPending} />
    </div>
  )
}

const file = (path: string) => path.split("/").at(-1) ?? path

const QUALITY_TEXT = { hires: "text-q-hires", lossless: "text-q-lossless", lossy: "text-q-lossy", unknown: "" } as const

/** How each kind of finding reads, and what fixing it does. */
function wording(finding: HealthFinding) {
  const { artist, album } = parts(finding.folders[0])
  switch (finding.kind) {
    case "split-album":
      return {
        icon: FolderInput,
        title: `${finding.album ?? album} by ${finding.album_artist ?? artist} is in ${finding.folders.length} folders`,
        action: "Merge",
        effect: `Moves ${plural(finding.files, "track")} into the first folder.`,
      }
    case "duplicate-album":
      return {
        icon: Layers,
        title: `${finding.album ?? album} by ${finding.album_artist ?? artist}, ${finding.copies.length} times`,
        action: finding.copies.length > 2 ? `Remove ${finding.copies.length - 1}` : "Remove 1",
        effect: "",
      }
    case "mixed-quality":
      return {
        icon: AudioLines,
        title: `${finding.album ?? album} by ${finding.album_artist ?? artist}, mixed quality`,
        action: "",
        effect: "",
      }
    case "mixed-album":
      return {
        icon: Disc3,
        title: `${finding.album ?? album} shows up as more than one album`,
        action: "Make it one album",
        effect: [
          finding.retag && `Retags ${plural(finding.retag, "track")}.`,
          finding.strays.length && `Moves ${plural(finding.strays.length, "track")} to their own albums.`,
        ]
          .filter(Boolean)
          .join(" "),
      }
    default:
      return {
        icon: Copy,
        title: `${plural(finding.duplicates.length, "track")} twice in ${album || artist}`,
        action: "Keep the best",
        effect: "",
      }
  }
}

function FindingRow({
  finding,
  onDone,
  onUndo,
  fixing = false,
  preview = false,
}: {
  finding: HealthFinding
  onDone: () => void
  onUndo: (batch: string) => void
  fixing?: boolean
  /** Found by a check still running: shown, not acted on yet. */
  preview?: boolean
}) {
  const [confirming, setConfirming] = useState(false)
  const fix = useMutation({
    // A job on the server: the row says Fixing until it ends, and the toast offers Undo.
    mutationFn: () => runJob("POST", "/library/health/fix", { id: finding.id }),
    onSuccess: (job) => doneToast(job, onUndo),
    onError: (e) => toast(errorText(e), "error"),
    onSettled: onDone,
  })
  const ignore = useMutation({
    mutationFn: () => call("POST", "/library/health/ignore", { key: finding.key }),
    onSuccess: () => {
      toast("Ignored")
      onDone()
    },
    onError: (e) => toast(errorText(e), "error"),
  })
  const words = wording(finding)
  const Icon = words.icon
  const act = () => {
    // Removing a whole copy always asks twice, however small.
    if ((finding.files > CONFIRM_OVER || finding.kind === "duplicate-album") && !confirming) {
      setConfirming(true)
      window.setTimeout(() => setConfirming(false), 4000)
      return
    }
    setConfirming(false)
    fix.mutate()
  }

  return (
    <li className="flex items-start gap-3 px-1 py-4">
      <Icon className="mt-0.5 size-5 shrink-0 text-muted-foreground" strokeWidth={1.8} />
      <div className="min-w-0 flex-1">
        <AlbumLink
          artist={finding.album_artist ?? parts(finding.folders[0]).artist}
          title={finding.album ?? parts(finding.folders[0]).album}
          className="block type-body font-medium text-pretty"
        >
          {words.title}
        </AlbumLink>
        {finding.kind === "split-album" && (
          <ul className="mt-1 space-y-0.5 type-footnote">
            {finding.folders.map((folder, i) => (
              <li key={folder} className="flex min-w-0 gap-2">
                <span className={cn("shrink-0", i === 0 ? "text-q-lossless" : "text-muted-foreground")}>
                  {i === 0 ? "Keep" : "Merge"}
                </span>
                <span className="truncate text-muted-foreground" title={folder}>
                  {folder}
                </span>
              </li>
            ))}
          </ul>
        )}
        {finding.kind === "duplicate-album" && (
          <ul className="mt-1 space-y-1 type-footnote">
            {finding.copies.map((copy, i) => (
              <li key={copy.folder} className="flex min-w-0 items-center gap-2" title={copy.folder}>
                <span
                  className={cn(
                    "flex size-4 shrink-0 items-center justify-center rounded-full border",
                    i === 0 ? "border-primary bg-primary text-primary-foreground" : "border-tertiary-foreground",
                  )}
                  aria-label={i === 0 ? "Kept" : "Removed"}
                >
                  {i === 0 && <Check className="size-3" strokeWidth={3} />}
                </span>
                <span className={cn("shrink-0 font-medium", QUALITY_TEXT[tierOf(copy.quality)])}>
                  {copy.quality_label ?? "Unknown"}
                </span>
                <span className="min-w-0 flex-1 truncate text-muted-foreground">{copy.folder}</span>
                <span className="shrink-0 text-muted-foreground tabular-nums">{formatBytes(copy.bytes)}</span>
              </li>
            ))}
          </ul>
        )}
        {finding.kind === "mixed-quality" && (
          <ul className="mt-2 space-y-0.5 type-footnote" title={finding.folders[0]}>
            {finding.copies.map((copy) => (
              <li key={copy.quality_label ?? "unknown"} className="flex min-w-0 gap-2">
                <span className={cn("shrink-0 font-medium", QUALITY_TEXT[tierOf(copy.quality)])}>
                  {copy.quality_label ?? "Unknown"}
                </span>
                <span className="text-muted-foreground tabular-nums">{plural(copy.tracks, "track")}</span>
              </li>
            ))}
          </ul>
        )}
        {finding.kind === "mixed-album" && (
          <p className="mt-1 truncate type-footnote text-muted-foreground" title={finding.folders[0]}>
            {finding.folders[0]}
          </p>
        )}
        {finding.kind === "mixed-album" && finding.strays.length > 0 && (
          <ul className="mt-1 space-y-0.5 type-footnote text-muted-foreground">
            {finding.strays.map((stray) => (
              <li key={stray} className="truncate" title={stray}>
                Belongs elsewhere: {file(stray)}
              </li>
            ))}
          </ul>
        )}
        {finding.kind === "duplicate-tracks" && (
          <ul className="mt-1 space-y-0.5 type-footnote text-muted-foreground">
            {finding.duplicates.map((copies) => (
              <li key={copies[0]} className="truncate" title={copies.join("\n")}>
                {copies.map(file).join(", ")}
              </li>
            ))}
          </ul>
        )}
        {words.effect && <p className="mt-1 type-footnote text-pretty text-muted-foreground">{words.effect}</p>}
      </div>
      <div className="flex shrink-0 items-center gap-1">
        <Button
          variant="ghost"
          size="icon"
          aria-label="Ignore"
          title="Ignore"
          onClick={() => ignore.mutate()}
          disabled={ignore.isPending || fix.isPending || fixing || preview}
        >
          <EyeOff />
        </Button>
        {finding.kind === "mixed-quality" ? (
          // Only flagged: a better copy goes through Review like any other.
          <BestCopyButton
            album={(() => {
              const artist = finding.album_artist ?? parts(finding.folders[0]).artist
              const album = finding.album ?? parts(finding.folders[0]).album
              // The better copy takes this album's place, not a second one beside it.
              return { artist, album, again: true, target_album: { artist, album } }
            })()}
            size="sm"
            label="Find a better copy"
          />
        ) : (
          !preview && (
            <Button variant={confirming ? "default" : "outline"} size="sm" onClick={act} disabled={fix.isPending || fixing}>
              {(fix.isPending || fixing) && <Spinner />}
              {fix.isPending || fixing ? "Fixing" : confirming ? `Tap again: ${plural(finding.files, "file")}` : words.action}
            </Button>
          )
        )}
      </div>
    </li>
  )
}

function IgnoredNote({ count, onDone }: { count: number; onDone: () => void }) {
  const unignore = useMutation({
    mutationFn: () => call("DELETE", "/library/health/ignore"),
    onSuccess: onDone,
    onError: (e) => toast(errorText(e), "error"),
  })
  return (
    <p className="flex items-center gap-3 border-b px-1 py-3 type-footnote text-muted-foreground">
      <span className="min-w-0 flex-1">{plural(count, "ignored finding")} not shown</span>
      <Button variant="ghost" size="sm" onClick={() => unignore.mutate()} disabled={unignore.isPending}>
        Show again
      </Button>
    </p>
  )
}

const CHANGE_WORDS: Record<string, string> = { removed: "In the trash", moved: "Moved", retagged: "Tags changed" }

function TrashList({ batches, onUndo, busy }: { batches: TrashBatch[]; onUndo: (id: string) => void; busy: boolean }) {
  if (!batches.length) return null
  return (
    <section className="px-1 py-5">
      <h3 className="type-body font-semibold">Recent changes</h3>
      <ol className="mt-4 border-l border-border/80 pl-5">
        {batches.map((batch) => (
          <TrashRow
            key={batch.id}
            batch={batch}
            onUndo={() => onUndo(batch.id)}
            busy={busy}
          />
        ))}
      </ol>
    </section>
  )
}

function TrashRow({ batch, onUndo, busy }: { batch: TrashBatch; onUndo: () => void; busy: boolean }) {
  const counts = Object.entries(
    batch.changes.reduce<Record<string, number>>((n, c) => ({ ...n, [c.kind]: (n[c.kind] ?? 0) + 1 }), {}),
  )
    .map(([kind, n]) => `${n} ${(CHANGE_WORDS[kind] ?? kind).toLowerCase()}`)
    .join(", ")
  return (
    <li className="relative pb-5 last:pb-0">
      <span className="absolute top-1.5 -left-[25px] size-2.5 rounded-full bg-tertiary-foreground ring-4 ring-background" aria-hidden />
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <p className="type-body text-pretty">{batch.label ?? "Changes to your library"}</p>
          <p className="type-footnote text-muted-foreground">
            {formatAgo(batch.created_at)}, {counts}
          </p>
        </div>
        {batch.may_undo && (
          <Button variant="ghost" size="sm" onClick={onUndo} disabled={busy} className="shrink-0">
            <Undo2 /> Undo
          </Button>
        )}
      </div>
      <details className="mt-1 type-footnote">
        <summary className="cursor-pointer text-muted-foreground select-none hover:text-foreground">
          Show {plural(batch.changes.length, "file")}
        </summary>
        <ul className="mt-1 space-y-1 border-l pl-3">
          {batch.changes.map((change) => (
            <li key={`${change.kind}:${change.path}`} className="min-w-0">
              <span className="text-muted-foreground">{CHANGE_WORDS[change.kind] ?? change.kind}: </span>
              <span className="break-words">{change.path}</span>
              {change.to && <span className="block break-words text-muted-foreground">→ {change.to}</span>}
            </li>
          ))}
        </ul>
      </details>
    </li>
  )
}
