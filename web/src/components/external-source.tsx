import { LoaderCircle } from "lucide-react"
import { useState } from "react"

import { Choice } from "@/components/choice"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { errorText } from "@/lib/api"
import {
  type ExternalMode,
  type ExternalSource,
  type ExternalSourceUpdate,
  useExternalSource,
  useSaveExternalSource,
  useTestExternalSource,
} from "@/lib/external"
import { cn } from "@/lib/utils"

const YT_DLP_ARGUMENTS = [
  "--extract-audio",
  "--audio-format",
  "flac",
  "--embed-metadata",
  "-o",
  "{output}/%(title)s.%(ext)s",
  "{url}",
]

const MODES = [
  { value: "command", label: "Command" },
  { value: "webhook", label: "Webhook" },
] as const satisfies readonly { value: ExternalMode; label: string }[]

const EMPTY: ExternalSource = {
  enabled: false,
  mode: "command",
  program: "",
  arguments: [],
  check_arguments: [],
  webhook_url: "",
  secret_set: false,
  name: "",
  custom_name: "",
  fallback: false,
  fallback_per_day: 5,
}

type Draft = Omit<ExternalSourceUpdate, "secret" | "name" | "fallback_per_day"> & {
  secret: string
  name: string
  fallback_per_day: number
}

const draftOf = (s: ExternalSource): Draft => ({
  enabled: s.enabled,
  mode: s.mode,
  program: s.program,
  arguments: s.arguments,
  check_arguments: s.check_arguments,
  webhook_url: s.webhook_url,
  secret: "",
  name: s.custom_name,
  fallback: s.fallback,
  fallback_per_day: s.fallback_per_day,
})

/** Point delune at a downloader you trust, for links it can't fetch itself. */
export function ExternalSourcePanel() {
  const saved = useExternalSource(true)
  const save = useSaveExternalSource()
  const test = useTestExternalSource()
  const [draft, setDraft] = useState<Draft | null>(null)
  const source = saved.data ?? EMPTY
  const current = draft ?? draftOf(source)
  const dirty = draft !== null
  const edit = (patch: Partial<Draft>) => {
    test.reset()
    setDraft({ ...current, ...patch })
  }
  const submit = () => {
    // An empty secret field keeps the saved one.
    const update: ExternalSourceUpdate = { ...current, secret: current.secret.trim() === "" ? null : current.secret }
    save.mutate(update, { onSuccess: () => setDraft(null) })
  }

  if (!saved.data && saved.isPending) return <div className="h-40 animate-pulse rounded-2xl bg-muted/40" />

  return (
    <div>
      <div className="divide-y border-y">
        <label className="flex cursor-pointer items-center gap-4 px-1 py-3">
          <span className="min-w-0 flex-1 type-body">Use my own downloader</span>
          <Switch checked={current.enabled} onCheckedChange={(enabled) => edit({ enabled })} />
        </label>

        {current.enabled && (
          <>
            <Row label="Name">
              <Input
                aria-label="Name"
                value={current.name}
                onChange={(e) => edit({ name: e.target.value })}
                placeholder={source.name || "yt-dlp"}
                maxLength={40}
                spellCheck={false}
                className="h-9 sm:flex-1"
              />
            </Row>
            <Row label="Mode">
              <Choice
                value={current.mode}
                onChange={(mode) => edit({ mode })}
                options={MODES}
                label="Mode"
                className="h-9"
              />
            </Row>
            {current.mode === "command" ? (
              <>
                <Row label="Program">
                  <Input
                    aria-label="Program"
                    value={current.program}
                    onChange={(e) => edit({ program: e.target.value })}
                    placeholder="yt-dlp"
                    spellCheck={false}
                    className="h-9 sm:flex-1"
                  />
                </Row>
                <Row label="Arguments" top>
                  <textarea
                    aria-label="Arguments, one per line"
                    rows={6}
                    value={current.arguments.join("\n")}
                    onChange={(e) => edit({ arguments: e.target.value.split("\n") })}
                    placeholder={YT_DLP_ARGUMENTS.join("\n")}
                    spellCheck={false}
                    className="w-full rounded-lg border bg-background/50 px-3 py-2 font-mono type-detail outline-none focus:border-primary/50 sm:flex-1"
                  />
                </Row>
                <Row label="Check with">
                  <Input
                    aria-label="Check with"
                    value={current.check_arguments.join(" ")}
                    onChange={(e) => edit({ check_arguments: e.target.value.split(" ") })}
                    placeholder="--version"
                    spellCheck={false}
                    className="h-9 font-mono sm:flex-1"
                  />
                </Row>
              </>
            ) : (
              <>
                <Row label="Address">
                  <Input
                    type="url"
                    inputMode="url"
                    aria-label="Webhook address"
                    value={current.webhook_url}
                    onChange={(e) => edit({ webhook_url: e.target.value })}
                    placeholder="https://downloader.example.com/hook"
                    spellCheck={false}
                    className="h-9 sm:flex-1"
                  />
                </Row>
                <Row label="Secret">
                  <Input
                    type="password"
                    aria-label="Secret"
                    autoComplete="new-password"
                    value={current.secret}
                    onChange={(e) => edit({ secret: e.target.value })}
                    placeholder={source.secret_set ? "Saved" : "None"}
                    className="h-9 sm:flex-1"
                  />
                  {source.secret_set && (
                    <Button variant="ghost" size="sm" onClick={() => save.mutate({ ...draftOf(source), secret: "" })}>
                      Remove
                    </Button>
                  )}
                </Row>
              </>
            )}
            <label className="flex cursor-pointer items-center gap-4 px-1 py-3">
              <span className="min-w-0 flex-1 type-body">Use as fallback</span>
              <Switch checked={current.fallback} onCheckedChange={(fallback) => edit({ fallback })} />
            </label>
            {current.fallback && (
              <Row label="A day">
                <Input
                  type="number"
                  inputMode="numeric"
                  aria-label="Fallback fetches a day"
                  min={0}
                  max={50}
                  value={current.fallback_per_day}
                  onChange={(e) => edit({ fallback_per_day: Math.max(0, Math.min(50, Number(e.target.value) || 0)) })}
                  className="h-9 w-24"
                />
              </Row>
            )}
          </>
        )}
      </div>

      <div className="mt-4 flex flex-wrap items-center gap-3">
        {dirty ? (
          <>
            <Button onClick={submit} disabled={save.isPending}>
              {save.isPending && <LoaderCircle className="animate-spin" />} Save
            </Button>
            <Button variant="ghost" onClick={() => setDraft(null)} disabled={save.isPending}>
              Discard
            </Button>
            {current.enabled && current.mode === "command" && !current.program && (
              <Button
                variant="ghost"
                onClick={() => edit({ program: "yt-dlp", arguments: YT_DLP_ARGUMENTS, check_arguments: ["--version"] })}
              >
                Use yt-dlp
              </Button>
            )}
          </>
        ) : (
          source.enabled && (
            <Button variant="outline" onClick={() => test.mutate()} disabled={test.isPending}>
              {test.isPending && <LoaderCircle className="animate-spin" />} Test
            </Button>
          )
        )}
        {test.data && (
          <p className={cn("min-w-0 truncate type-detail", test.data.ok ? "text-q-lossless" : "text-destructive")}>
            {test.data.line}
          </p>
        )}
        {(save.isError || test.isError) && (
          <p className="min-w-0 type-detail text-destructive">{errorText(save.error ?? test.error)}</p>
        )}
      </div>
    </div>
  )
}

function Row({ label, top, children }: { label: string; top?: boolean; children: React.ReactNode }) {
  return (
    <div
      className={cn("flex flex-col gap-2 px-1 py-3 sm:flex-row sm:gap-4", top ? "sm:items-start" : "sm:items-center")}
    >
      <span className={cn("min-w-0 type-body sm:w-32 sm:shrink-0", top && "sm:pt-2")}>{label}</span>
      {children}
    </div>
  )
}
