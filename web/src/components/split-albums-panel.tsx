import { useQuery, useQueryClient } from "@tanstack/react-query"
import { ArrowRight, ChevronDown, RefreshCw } from "lucide-react"
import { useState } from "react"

import { Cover } from "@/components/cover"
import { AlbumLink, CheckFailed, CheckingLine, StaleCheck } from "@/components/library-check-state"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { ApiError, errorText, toApiError } from "@/lib/api"
import type {
  AlbumTag,
  LibraryJob,
  LibrarySplits,
  SplitFileChange,
  SplitFinding,
  SplitOrder,
  SplitPlan,
} from "@/lib/api.generated"
import { runJob } from "@/lib/library-jobs"
import { useArtwork } from "@/lib/artwork"
import { plural } from "@/lib/format"
import { checkPhase, pollWhileChecking } from "@/lib/library-checks"
import { useOptimisticStart, useStarts } from "@/lib/optimistic"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { cn } from "@/lib/utils"
import { Spinner } from "@/components/ui/spinner"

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
  disc: "Disc",
  track: "Track",
  "track-total": "Tracks",
}

const BLOCKED: Record<NonNullable<SplitFinding["blocked"]>, string> = {
  "other-album": "Another album's tracks are in here.",
  copies: "Some tracks are here twice. Duplicates sorts it.",
  "too-big": "Too many tracks to fix at once.",
  "no-album-artist": "No album artist. Tags and covers looks it up.",
  crowded: "Its parts number different songs the same.",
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
      return {
        checked_at: null,
        checking: false,
        ...data,
        findings: Array.isArray(data?.findings) ? data.findings : [],
      } as LibrarySplits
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

/** A Fix pressed: on an album spelt two ways, with the name picked; on a crowded one, the piece put after. */
type Pressed = { finding: SplitFinding; keep?: string; after?: string }

/** Albums Navidrome shows as several, and the tags that make one again. */
export function SplitAlbumsPanel() {
  const splits = useSplits()
  const client = useQueryClient()
  const me = useMe()
  const [rechecking, setRechecking] = useState(false)
  const recheckOne = async (id: string) => {
    try {
      client.setQueryData(KEY, await post<LibrarySplits>(`/check?id=${encodeURIComponent(id)}`))
    } catch {
      void client.invalidateQueries({ queryKey: KEY })
    }
  }
  const fix = useOptimisticStart<Pressed, LibraryJob, LibrarySplits>({
    queryKey: [...KEY],
    // A job on the server. One that changed since the check is checked again by itself, and
    // leaves the list when it's one album already.
    start: async ({ finding, keep, after }) => {
      try {
        return await runJob("POST", "/library/splits/fix", {
          id: finding.id,
          confirm: true,
          keep: keep ?? null,
          after: after ?? null,
        })
      } catch (e) {
        if (e instanceof ApiError && e.code === "changed") void recheckOne(finding.id)
        throw e
      }
    },
    show: () => (data) => data,
    key: ({ finding }) => finding.id,
    label: ({ finding, keep }) => keep ?? finding.album,
    quiet: true,
    alsoRefresh: [{ queryKey: ["library", "health"] }],
    onSuccess: (_, { finding, keep }) => toast(`${keep ?? finding.album} is one album again`),
  })
  const starts = useStarts<LibrarySplits>([...KEY])
  const [confirmAll, setConfirmAll] = useState(false)
  const [fixingAll, setFixingAll] = useState(false)
  const fixAll = async () => {
    if (!confirmAll) {
      setConfirmAll(true)
      window.setTimeout(() => setConfirmAll(false), 4000)
      return
    }
    setConfirmAll(false)
    setFixingAll(true)
    try {
      const job = await runJob("POST", "/library/splits/fix-all", { confirm: true })
      toast(
        job.fixed
          ? `${plural(job.fixed, "album")} one album again`
          : job.skipped
            ? `${plural(job.skipped, "album")} changed since the check. Check again.`
            : "Nothing to change",
      )
    } catch (e) {
      toast(errorText(e), "error")
    } finally {
      setFixingAll(false)
      void client.invalidateQueries({ queryKey: KEY })
      void client.invalidateQueries({ queryKey: ["library", "health"] })
    }
  }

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
        {me.admin && findings.filter((f) => !f.blocked && !f.asks).length > 1 && (
          <Button
            variant={confirmAll ? "default" : "outline"}
            size="sm"
            onClick={() => void fixAll()}
            disabled={fixingAll}
          >
            {fixingAll && <Spinner />}
            {fixingAll ? "Fixing" : confirmAll ? "Tap again: fix all" : "Fix all"}
          </Button>
        )}
        <Button variant="ghost" size="icon" aria-label="Check again" onClick={() => void recheck()} disabled={busy}>
          <Spinner icon={RefreshCw} spinning={busy} />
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
                fixing={fixingAll || start?.state === "starting"}
                failed={start?.state === "failed" ? (start.reason ?? "That didn't work.") : null}
                onFix={(keep) => fix.mutate({ finding, keep })}
                onOrder={(after, keep) => fix.mutate({ finding, after, keep })}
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
  onOrder,
}: {
  finding: SplitFinding
  admin: boolean
  fixing: boolean
  failed: string | null
  onFix: (keep?: string) => void
  onOrder: (after: string, keep?: string) => void
}) {
  const [open, setOpen] = useState(false)
  // Spelt two ways: the name its title shows, the one hovered in Fix's menu or picked.
  const [named, setNamed] = useState<string | null>(null)
  const [picked, setPicked] = useState<string | null>(null)
  const lookup = finding.spellings[0] ?? finding.album
  const art = useArtwork(finding.artist, lookup)
  return (
    <li className="py-4">
      <div className="flex items-center gap-3">
        <AlbumLink artist={finding.artist} title={lookup} className="shrink-0 rounded-lg">
          <Cover src={art.data?.thumb ?? null} alt={lookup} className="cover-small" />
        </AlbumLink>
        <button type="button" className="min-w-0 flex-1 text-left" onClick={() => setOpen(!open)} aria-expanded={open}>
          <p className="truncate type-body font-medium">{rowTitle(finding, named)}</p>
          <p className="truncate type-footnote text-muted-foreground">
            {finding.artist}, shows as {finding.pieces}
          </p>
          <p className="truncate type-footnote">
            {finding.kind === "folders"
              ? plural(finding.folders.length, "folder")
              : finding.kind === "mixed"
                ? finding.folders[0]
                : finding.blocked === "no-album-artist"
                  ? TAG_NAME["album-artist"]
                  : listTags(finding.differs)}
          </p>
        </button>
        <ChevronDown
          className={cn("size-4 shrink-0 text-muted-foreground transition-transform", open && "rotate-180")}
          aria-hidden
        />
        {admin && !finding.blocked && finding.spellings.length === 0 && (
          <Button variant="outline" size="sm" onClick={() => onFix()} disabled={fixing}>
            {fixing && <Spinner />}
            {fixing ? "Fixing" : "Fix"}
          </Button>
        )}
        {admin && !finding.blocked && finding.spellings.length > 0 && (
          // Nothing tells which spelling is right: Fix asks which name to keep.
          <DropdownMenu onOpenChange={(isOpen) => !isOpen && setNamed(picked)}>
            <DropdownMenuTrigger disabled={fixing} render={<Button variant="outline" size="sm" />}>
              {fixing && <Spinner />}
              {fixing ? "Fixing" : "Fix"}
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {finding.plans.map((plan) => (
                <DropdownMenuItem
                  key={plan.spelling}
                  onMouseEnter={() => setNamed(plan.spelling)}
                  onFocus={() => setNamed(plan.spelling)}
                  onClick={() => {
                    setPicked(plan.spelling)
                    setNamed(plan.spelling)
                    onFix(plan.spelling)
                  }}
                >
                  <span className="min-w-0">
                    <span className="block truncate">{plan.spelling}</span>
                    <span className="block truncate type-footnote text-muted-foreground">{planLine(plan)}</span>
                  </span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
        {admin && finding.blocked === "crowded" && finding.orders.length > 0 && (
          // Nothing shows which piece comes first: the person says.
          <DropdownMenu>
            <DropdownMenuTrigger disabled={fixing} render={<Button variant="outline" size="sm" />}>
              {fixing && <Spinner />}
              {fixing ? "Fixing" : "Fix"}
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {finding.orders.map((order) => (
                <DropdownMenuItem
                  key={`${order.after}\u001f${order.keep ?? ""}`}
                  onClick={() => onOrder(order.after, order.keep ?? undefined)}
                >
                  <span className="min-w-0">
                    <span className="block truncate">{orderTitle(order)}</span>
                    <span className="block truncate type-footnote text-muted-foreground">{planLine(order)}</span>
                  </span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>
      {failed && <p className="mt-2 type-footnote text-destructive">{failed}</p>}
      {finding.blocked && <p className="mt-2 type-footnote text-muted-foreground">{BLOCKED[finding.blocked]}</p>}
      {finding.asks && !finding.blocked && (
        <p className="mt-2 type-footnote text-muted-foreground">{askLine(finding)}</p>
      )}
      {open && finding.kind !== "tags" && (
        <ul className="mt-3 space-y-0.5 type-footnote">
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
      {open && finding.kind === "tags" && finding.spellings.length === 0 && finding.orders.length === 0 && (
        <Plan into={finding.into} extra={finding.extra} changes={finding.changes} />
      )}
      {open && finding.orders.length > 0 && (
        <div className="mt-3 space-y-4">
          {finding.orders.map((order) => (
            <section key={`${order.after}\u001f${order.keep ?? ""}`} className="min-w-0">
              <p className="truncate type-footnote font-medium">{orderTitle(order)}</p>
              <Plan into={order.into} extra={finding.extra} changes={order.changes} />
            </section>
          ))}
        </div>
      )}
      {open && finding.kind === "tags" && finding.spellings.length > 0 && <SpeltPlans finding={finding} />}
    </li>
  )
}

/** A row's title: spelt two ways, the name hovered or picked, else both names as the server sends them. */
export const rowTitle = (finding: SplitFinding, named: string | null) =>
  named && finding.spellings.includes(named) ? named : finding.album

/** Why a finding waits for someone to press Fix. */
export const askLine = (finding: SplitFinding) =>
  finding.spellings.length > 0 ? "Spelt two ways" : "Maybe two albums of one name"

/** A crowded album's fix that puts one piece after the other. */
export const orderTitle = (order: SplitOrder) =>
  order.keep ? `Put ${order.after} after ${order.first} as ${order.keep}` : `Put ${order.after} after ${order.first}`

/** What one fix does, in a line: how many tracks it retags, and where they all go. */
const planLine = (plan: SplitPlan | SplitOrder) =>
  [plan.changes.length ? `Retags ${plural(plan.changes.length, "track")}` : null, plan.into?.split("/").at(-1)]
    .filter(Boolean)
    .join(", into ")

/** An album spelt two ways: no fix of its own, each name's exactly as picking it does it. */
export function SpeltPlans({ finding }: { finding: SplitFinding }) {
  return (
    <div className="mt-3 space-y-4">
      {finding.plans.map((plan) => (
        <section key={plan.spelling} className="min-w-0">
          <p className="truncate type-footnote font-medium">{plan.spelling}</p>
          <Plan into={plan.into} extra={finding.extra} changes={plan.changes} />
        </section>
      ))}
    </div>
  )
}

/** A fix as its dry run: the folder it all goes into, worse copies to the trash, each track's tag changes. */
function Plan({ into, extra, changes }: { into: string | null; extra: string[]; changes: SplitFileChange[] }) {
  return (
    <>
      {(into || extra.length > 0) && (
        <ul className="mt-3 space-y-0.5 type-footnote">
          {into && (
            <li className="flex min-w-0 gap-2">
              <span className="shrink-0 text-q-lossless">Into</span>
              <span className="truncate text-muted-foreground" title={into}>
                {into}
              </span>
            </li>
          )}
          {extra.map((file) => (
            <li key={file} className="flex min-w-0 gap-2">
              <span className="shrink-0 text-muted-foreground">Trash</span>
              <span className="truncate text-muted-foreground" title={file}>
                {file.split("/").at(-1)}
              </span>
            </li>
          ))}
        </ul>
      )}
      <ul className="mt-3 space-y-3 type-footnote">
        {changes.map((file) => (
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
    </>
  )
}
