import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { FileAudio, Plus, ScanSearch } from "lucide-react"
import { useRef, useState } from "react"

import { Choice } from "@/components/choice"
import { SavedTick, SaveError } from "@/components/save-state"
import { SkeletonLines } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { CommitField } from "@/components/save-state"
import { api, type NamingOptions, errorText } from "@/lib/api"
import { useAutosave } from "@/lib/autosave"
import { toast } from "@/lib/toast"
import { type DetectedLayout, type NamingSettings, namingApi, useNamingSettings } from "@/lib/naming"
import { cn } from "@/lib/utils"

const PRESETS = [
  { label: "Artist, year and album", template: "{album_artist}/{year} - {album}[ ({edition})]/{track} - {title}" },
  { label: "Album with quality", template: "{album_artist}/{album} ({year}) [[{quality}]]/{track} {title}" },
  { label: "Everything in one folder", template: "{album_artist} - {album} - {track} - {title}" },
]

const DEFAULTS: NamingOptions = {
  track_padding: 2,
  multi_disc: "disc-prefix",
  illegal_replacement: "_",
  whitespace: "preserve",
  max_component_bytes: 200,
}

/**
 * Edit the template imports follow; people who manage delune change it. Everything saves as it
 * changes: a choice at once, the template when you leave it or press Enter (and only when it reads).
 */
export function NamingEditor({ editable }: { editable: boolean }) {
  const client = useQueryClient()
  const saved = useNamingSettings()
  // Only the template is typed; everything else saves the moment it's picked.
  const [draft, setDraft] = useState<string | null>(null)
  const [detected, setDetected] = useState<DetectedLayout | null>(null)
  const stored = saved.data ?? { template: PRESETS[0].template, options: DEFAULTS }
  const template = draft ?? stored.template
  const options = stored.options
  const save = useAutosave({
    queryKey: ["naming"],
    save: namingApi.update,
    optimistic: (_before: NamingSettings, next) => next,
    onSaved: () => {
      // A refused template stays as typed, with the reason under it.
      setDraft(null)
      void client.invalidateQueries({ queryKey: ["downloads"] })
    },
  })
  const persist = (next: NamingSettings) => {
    if (editable) save.save(next)
  }
  const setTemplate = (next: string) => persist({ template: next, options })
  const setOptions = (next: NamingOptions) => persist({ template: stored.template, options: next })
  const detect = useMutation({
    meta: { quiet: true },
    mutationFn: namingApi.detect,
    onSuccess: (layout) => {
      const before = stored
      setDetected(layout)
      persist({ template: layout.template, options: { ...options, ...layout.options } })
      toast(`Matches ${layout.matching} of ${layout.sampled}`, "info", {
        label: "Undo",
        run: () => {
          setDetected(null)
          persist(before)
        },
      })
    },
  })
  const input = useRef<HTMLInputElement>(null)

  const tokens = useQuery({
    queryKey: ["naming-tokens"],
    queryFn: ({ signal }) => api.namingTokens(signal),
    staleTime: Infinity,
  })
  const preview = useQuery({
    queryKey: ["naming-preview", template, options],
    queryFn: ({ signal }) => api.namingPreview(template, options, signal),
    placeholderData: (previous) => previous,
  })

  const error = preview.data && "error" in preview.data ? preview.data.error : null
  const examples = preview.data && "examples" in preview.data ? preview.data.examples : null

  const insert = (token: string) => {
    const el = input.current
    const text = `{${token}}`
    const start = el?.selectionStart ?? template.length
    const end = el?.selectionEnd ?? template.length
    setDraft(template.slice(0, start) + text + template.slice(end))
    requestAnimationFrame(() => {
      el?.focus()
      el?.setSelectionRange(start + text.length, start + text.length)
    })
  }

  // The template saves when it reads; one that doesn't stays as typed with its error under it.
  const commitTemplate = () => {
    if (draft === null || error) return
    if (draft !== stored.template) persist({ template: draft, options })
    else setDraft(null)
  }

  const preset = PRESETS.find((p) => p.template === template)
  const presetChoices = [
    ...PRESETS.map((p) => ({ value: p.template, label: p.label })),
    ...(preset ? [] : [{ value: template, label: "Your own" }]),
  ]

  return (
    <div className="space-y-6">
      <div>
        <div className="relative">
        <Input
          id="naming-template"
          ref={input}
          aria-label="Template"
          value={template}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commitTemplate}
          onKeyDown={(e) => {
            if (e.key === "Enter") commitTemplate()
            if (e.key === "Escape") setDraft(null)
          }}
          spellCheck={false}
          readOnly={!editable}
          aria-invalid={error ? true : undefined}
          className="h-12 rounded-xl bg-card/60 pr-10 font-mono type-body"
        />
          <SavedTick at={save.savedAt} pending={save.pending} className="absolute top-4 right-3" />
        </div>
        {error && (
          <p className="mt-2 type-footnote text-destructive">
            {capitalise(error.message)}:{" "}
            <span className="font-mono text-muted-foreground">
              {[...template].slice(0, error.position).join("")}
              <mark className="rounded bg-destructive/20 px-0.5 text-destructive">
                {[...template].slice(error.position, error.position + 1).join("") || " "}
              </mark>
              {[...template].slice(error.position + 1).join("")}
            </span>
          </p>
        )}
        <Preview examples={examples} dimmed={!!error} />
      </div>

      <div className="divide-y border-y">
        {editable && tokens.data && tokens.data.length > 0 && (
          <DropdownMenu>
            <DropdownMenuTrigger className="flex w-full items-center gap-4 py-3 text-left type-body text-primary outline-none hover:bg-accent/40 focus-visible:bg-accent/40">
              <Plus className="size-5 shrink-0" strokeWidth={1.8} />
              Add a field
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="max-h-80 w-72 overflow-y-auto p-2">
              {tokens.data.map((t) => (
                <DropdownMenuItem key={t.name} onClick={() => insert(t.name)} className="flex-col items-start gap-0 px-3 py-2">
                  <span className="type-body">{t.name.replace(/_/g, " ")}</span>
                  <span className="type-footnote text-muted-foreground">{t.description}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
        <Row label="Start from">
          <Choice
            label="Start from"
            value={template}
            onChange={setTemplate}
            options={presetChoices}
            className="h-9 max-w-[14rem]"
            disabled={!editable}
          />
        </Row>
        <Row label="Track numbers">
          <Choice
            label="Track numbers"
            value={String(options.track_padding)}
            onChange={(v) => setOptions({ ...options, track_padding: Number(v) })}
            options={[
              { value: "1", label: "1" },
              { value: "2", label: "01" },
              { value: "3", label: "001" },
            ]}
            className="h-9"
            disabled={!editable}
          />
        </Row>
        <Row label="Albums on several discs">
          <Choice
            label="Albums on several discs"
            value={options.multi_disc}
            onChange={(v) => setOptions({ ...options, multi_disc: v })}
            options={[
              { value: "disc-prefix", label: "2-03" },
              { value: "continuous", label: "15" },
              { value: "per-disc", label: "03" },
            ]}
            className="h-9"
            disabled={!editable}
          />
        </Row>
        <Row label="Spaces in names">
          <Choice
            label="Spaces in names"
            value={options.whitespace}
            onChange={(v) => setOptions({ ...options, whitespace: v })}
            options={[
              { value: "preserve", label: "Keep" },
              { value: "collapse", label: "Tidy" },
              { value: "underscore", label: "Use _" },
            ]}
            className="h-9"
            disabled={!editable}
          />
        </Row>
        <Row label="/ : ? become" htmlFor="naming-replacement">
          <CommitField
            id="naming-replacement"
            value={options.illegal_replacement}
            maxLength={3}
            readOnly={!editable}
            onCommit={(illegal_replacement) => setOptions({ ...options, illegal_replacement })}
            className="h-9 pointer-coarse:h-11 w-16 rounded-lg bg-background/50 text-center font-mono"
          />
        </Row>
        {editable && (
          <button
            type="button"
            disabled={detect.isPending}
            onClick={() => detect.mutate()}
            className="flex w-full items-center gap-4 py-3 text-left type-body outline-none hover:bg-accent/40 focus-visible:bg-accent/40 disabled:opacity-60"
          >
            {detect.isPending ? (
              <Spinner className="size-5 shrink-0 text-muted-foreground" />
            ) : (
              <ScanSearch className="size-5 shrink-0 text-muted-foreground" strokeWidth={1.8} />
            )}
            <span className="min-w-0 flex-1">Match my library</span>
            {detected && (
              <span className="type-footnote text-muted-foreground tabular-nums">
                {detected.matching} of {detected.sampled}
              </span>
            )}
          </button>
        )}
        {detect.isError && <p className="py-2 type-footnote text-destructive">{errorText(detect.error)}</p>}
      </div>

      <SaveError error={save.error} retry={save.retry} />
    </div>
  )
}

/** A flat label/value row. */
function Row({ label, htmlFor, children }: { label: string; htmlFor?: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-4 py-3">
      <label htmlFor={htmlFor} className="min-w-0 flex-1 type-body">
        {label}
      </label>
      {children}
    </div>
  )
}

/** What two imports will be called: folders quiet, the file itself in full. */
function Preview({ examples, dimmed }: { examples: { label: string; path: string }[] | null; dimmed: boolean }) {
  if (!examples) {
    return <SkeletonLines count={2} className="mt-3" />
  }
  return (
    <ul
      aria-label="How imports will be named"
      className={cn("mt-3 space-y-1 font-mono type-footnote transition-opacity", dimmed && "opacity-40")}
    >
      {examples.map((example) => {
        const parts = example.path.split("/")
        const file = parts.pop()
        return (
          <li key={example.label} title={example.label} className="flex min-w-0 items-start gap-2">
            <FileAudio className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
            <span className="min-w-0 break-words">
              {parts.map((folder, i) => (
                <span key={`${i}-${folder}`} className="text-muted-foreground">
                  {folder}
                  <span className="px-0.5 text-tertiary-foreground">/</span>
                </span>
              ))}
              <span className="text-foreground">{file}</span>
            </span>
          </li>
        )
      })}
    </ul>
  )
}

function capitalise(s: string) {
  return s.charAt(0).toUpperCase() + s.slice(1)
}
