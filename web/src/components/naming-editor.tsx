import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { FileAudio, LoaderCircle, Plus, ScanSearch } from "lucide-react"
import { useRef, useState } from "react"

import { Choice } from "@/components/choice"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { api, type NamingOptions, errorText } from "@/lib/api"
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

/** Edit the template imports follow; people who manage delune can save it. */
export function NamingEditor({ editable }: { editable: boolean }) {
  const client = useQueryClient()
  const saved = useNamingSettings()
  const [draft, setDraft] = useState<NamingSettings | null>(null)
  const [detected, setDetected] = useState<DetectedLayout | null>(null)
  const current = draft ?? saved.data ?? { template: PRESETS[0].template, options: DEFAULTS }
  const { template, options } = current
  const setTemplate = (next: string) => setDraft({ ...current, template: next })
  const setOptions = (next: NamingOptions) => setDraft({ ...current, options: next })
  const dirty =
    draft !== null &&
    (draft.template !== saved.data?.template || JSON.stringify(draft.options) !== JSON.stringify(saved.data?.options))

  const save = useMutation({
    meta: { quiet: true },
    mutationFn: namingApi.update,
    onSuccess: (next) => {
      client.setQueryData(["naming"], next)
      setDraft(null)
      setDetected(null)
      void client.invalidateQueries({ queryKey: ["downloads"] })
    },
  })
  const detect = useMutation({
    meta: { quiet: true },
    mutationFn: namingApi.detect,
    onSuccess: (layout) => {
      setDetected(layout)
      setDraft({ template: layout.template, options: { ...options, ...layout.options } })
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
    setTemplate(template.slice(0, start) + text + template.slice(end))
    requestAnimationFrame(() => {
      el?.focus()
      el?.setSelectionRange(start + text.length, start + text.length)
    })
  }

  const preset = PRESETS.find((p) => p.template === template)
  const presetChoices = [
    ...PRESETS.map((p) => ({ value: p.template, label: p.label })),
    ...(preset ? [] : [{ value: template, label: "Your own" }]),
  ]

  return (
    <div className="space-y-6">
      <div>
        <Input
          id="naming-template"
          ref={input}
          aria-label="Template"
          value={template}
          onChange={(e) => setTemplate(e.target.value)}
          spellCheck={false}
          readOnly={!editable}
          aria-invalid={error ? true : undefined}
          className="h-12 rounded-xl bg-card/60 font-mono type-body"
        />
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
            <DropdownMenuTrigger className="flex w-full items-center gap-4 px-1 py-3 text-left type-body text-primary outline-none hover:bg-accent/40 focus-visible:bg-accent/40">
              <Plus className="size-5 shrink-0" strokeWidth={1.8} />
              Add a field
            </DropdownMenuTrigger>
            <DropdownMenuContent align="start" className="max-h-80 w-72 overflow-y-auto p-1.5">
              {tokens.data.map((t) => (
                <DropdownMenuItem key={t.name} onClick={() => insert(t.name)} className="flex-col items-start gap-0 px-2.5 py-2">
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
          <Input
            id="naming-replacement"
            value={options.illegal_replacement}
            maxLength={3}
            readOnly={!editable}
            onChange={(e) => setOptions({ ...options, illegal_replacement: e.target.value })}
            className="h-9 w-16 rounded-lg bg-background/50 text-center font-mono"
          />
        </Row>
        {editable && (
          <button
            type="button"
            disabled={detect.isPending}
            onClick={() => detect.mutate()}
            className="flex w-full items-center gap-4 px-1 py-3 text-left type-body outline-none hover:bg-accent/40 focus-visible:bg-accent/40 disabled:opacity-60"
          >
            {detect.isPending ? (
              <LoaderCircle className="size-5 shrink-0 animate-spin text-muted-foreground" />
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
        {detect.isError && <p className="px-1 py-2 type-footnote text-destructive">{errorText(detect.error)}</p>}
      </div>

      {editable && (dirty || save.isError) && (
        <div className="sticky bottom-[calc(var(--chrome-bottom)+1rem)] z-10 flex items-center gap-3 rounded-2xl border bg-card/95 px-4 py-3 shadow-lg backdrop-blur">
          <p className="min-w-0 flex-1 type-footnote text-destructive">{save.isError && errorText(save.error)}</p>
          <Button
            variant="ghost"
            onClick={() => {
              setDraft(null)
              setDetected(null)
            }}
            disabled={save.isPending}
          >
            Discard
          </Button>
          <Button onClick={() => save.mutate(current)} disabled={!!error || save.isPending}>
            {save.isPending && <LoaderCircle className="animate-spin" />} Save
          </Button>
        </div>
      )}
    </div>
  )
}

/** A flat label/value row. */
function Row({ label, htmlFor, children }: { label: string; htmlFor?: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-4 px-1 py-2.5">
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
    return (
      <div className="mt-3 space-y-2" aria-hidden>
        <div className="h-4 w-4/5 animate-pulse rounded bg-muted/40" />
        <div className="h-4 w-3/5 animate-pulse rounded bg-muted/40" />
      </div>
    )
  }
  return (
    <ul
      aria-label="How imports will be named"
      className={cn("mt-3 space-y-1.5 font-mono type-footnote transition-opacity", dimmed && "opacity-40")}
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
