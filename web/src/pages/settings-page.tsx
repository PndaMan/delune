import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import {
  Activity,
  ArrowDown,
  ArrowDownToLine,
  ArrowUp,
  Bell,
  Camera,
  ChevronLeft,
  ChevronRight,
  Globe,
  HeartPulse,
  Image as ImageIcon,
  KeyRound,
  Library,
  Lock,
  LogOut,
  Mic2,
  Minus,
  MoonStar,
  Palette,
  Plug,
  Plus,
  Server,
  Share2,
  Sparkles,
  UserMinus,
  UserPlus,
  UserRound,
  Users,
} from "lucide-react"
import { createContext, useContext, useEffect, useRef, useState } from "react"

import { AlertsPanel } from "@/components/alerts-panel"
import { Choice } from "@/components/choice"
import { ConfirmStrip } from "@/components/confirm-strip"
import { DiagnosticsPanel } from "@/components/diagnostics-panel"
import { ServicesPanel } from "@/components/services-panel"
import { LibraryHealthPanel } from "@/components/library-health-panel"
import { LibraryTagsPanel } from "@/components/library-tags-panel"
import { SplitAlbumsPanel } from "@/components/split-albums-panel"
import { ListenBrainzLink } from "@/components/listenbrainz-link"
import { LastfmLink } from "@/components/lastfm-link"
import { StoragePanel, StorageRow } from "@/components/storage-panel"
import { UnplayedPanel } from "@/components/unplayed-panel"
import { BandcampGlyph, BandcampGroup } from "@/components/bandcamp"
import { ConnectionsForm } from "@/components/connections-form"
import { ExternalSourcePanel } from "@/components/external-source"
import { NamingEditor } from "@/components/naming-editor"
import { ConcertCityRow, UpgradesPanel } from "@/components/watch-rows"
import { InviteDialog, ResetPasswordDialog } from "@/components/password-dialog"
import { SharingSettingsPanel, TransfersPanel } from "@/components/sharing-settings"
import { describeSoulseek, useSoulseekStatus } from "@/components/soulseek-indicator"
import { Moon } from "@/components/moon"
import { CommitField, SavedTick, SaveError } from "@/components/save-state"
import { SkeletonRows } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import { Avatar } from "@/components/profile-menu"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { ACCENTS, avatarUrl, THEMES, useSetAppearance, useSetAvatar, useSetPreferences } from "@/lib/appearance"
import { type AutomationSettings, saveAutomation, useAutomation } from "@/lib/automation"
import { useAutosave } from "@/lib/autosave"
import { useBack } from "@/lib/back"
import { useUndoableRemoval } from "@/lib/removal"
import { formatAgo, plural } from "@/lib/format"
import {
  firstName,
  mayEdit,
  mayEditQuota,
  mayGrant,
  mayInvite,
  mayPickRole,
  mayResetPassword,
  PERMISSION_LABELS,
  personLine,
  ROLE_LABELS,
  serverSettingsAccess,
} from "@/lib/roles"
import { quotaLabel, stepQuota, type QuotaKey } from "@/lib/quota"
import { MIN_QUALITY_LABELS, type MinQuality } from "@/lib/wishlist"
import type { ServerSettings, ServerSettingsUpdate } from "@/lib/api.generated"
import { useMe, useSignOut } from "@/lib/session"
import { useSetupStatus } from "@/lib/setup"
import { PageFrame } from "@/pages/placeholder-pages"
import {
  api,
  toApiError,
  type MemberDefaults,
  type People,
  type Permissions,
  type Person,
  PROVIDER_NAMES,
  type Quota,
  type Role,
  type SessionInfo,
  type SoulseekStatus,
  errorText,
} from "@/lib/api"
import { cn } from "@/lib/utils"

const UPGRADE_OPTIONS: { value: AutomationSettings["upgrade_to"]; label: string }[] = [
  { value: "lossless", label: "Lossless" },
  { value: "hi-res", label: "Hi-res" },
]

const PREFERRED_OPTIONS: { value: AutomationSettings["preferred_quality"]; label: string }[] = [
  { value: "highest", label: "Highest" },
  { value: "cd", label: "CD quality" },
]

const anyone = () => true

/** Lets a group swap the phone back link for its own, like People going back from a person. */
type Back = { label: string; go: () => void } | null
const BackContext = createContext<(back: Back) => void>(() => {})

const GROUPS = [
  {
    id: "account",
    section: "you",
    title: "Account",
    icon: UserRound,
    needs: anyone,
    panel: () => (
      <>
        <Account />
        <PreferencesRows />
        <ListenBrainzLink />
        <LastfmLink />
        <ConcertCityRow />
      </>
    ),
  },
  {
    id: "notifications",
    section: "you",
    title: "Notifications",
    icon: Bell,
    needs: anyone,
    panel: () => <AlertsPanel />,
  },
  {
    id: "appearance",
    section: "you",
    title: "Appearance",
    icon: Palette,
    needs: anyone,
    panel: () => <AppearancePicker />,
  },
  {
    id: "bandcamp",
    section: "you",
    title: "Bandcamp",
    icon: BandcampGlyph,
    needs: anyone,
    panel: () => <BandcampGroup />,
  },
  {
    id: "unplayed",
    section: "you",
    title: "Never played",
    icon: MoonStar,
    // Everyone else has it under Library and imports.
    needs: (p: Permissions) => !(p.settings || p.delete || p.people || p.approve),
    panel: () => <UnplayedPanel />,
  },
  {
    id: "sharing",
    section: "soulseek",
    title: "Sharing",
    icon: Share2,
    needs: (p: Permissions) => p.settings,
    panel: () => <SharingSettingsPanel />,
  },
  {
    id: "transfers",
    section: "soulseek",
    title: "Downloads",
    icon: ArrowDownToLine,
    needs: (p: Permissions) => p.settings,
    panel: () => <TransfersPanel />,
  },
  {
    id: "library",
    section: "library",
    title: "Library and imports",
    icon: Library,
    // Naming and import options are server settings; the library check is for people who may delete,
    // storage for people who manage others, upgrades for people who may approve.
    needs: (p: Permissions) => p.settings || p.delete || p.people || p.approve,
    panel: () => <LibraryGroup />,
  },
  {
    id: "automation",
    section: "library",
    title: "Automation",
    icon: Sparkles,
    needs: (p: Permissions) => p.settings,
    panel: () => <AutomationSettingsPanel />,
  },
  {
    id: "people",
    section: "server",
    title: "People",
    icon: Users,
    needs: (p: Permissions) => p.people,
    panel: () => <PeopleSettings />,
  },
  {
    id: "server",
    section: "server",
    title: "Server",
    icon: Server,
    // People managers see the addresses they hand out; changing them is a server setting.
    needs: (p: Permissions) => p.settings || p.people,
    panel: () => <ServerSettingsPanel />,
  },
  {
    id: "connections",
    section: "server",
    title: "Connections",
    icon: Plug,
    needs: (p: Permissions) => p.settings,
    panel: () => <ConnectionsGroup />,
  },
  {
    id: "sources",
    section: "server",
    title: "Other sources",
    icon: Globe,
    needs: (p: Permissions) => p.settings,
    panel: () => <OtherSourcesGroup />,
  },
  {
    id: "services",
    section: "server",
    title: "Services",
    icon: Activity,
    needs: (p: Permissions) => p.settings,
    panel: () => <ServicesPanel />,
  },
  {
    id: "health",
    section: "server",
    title: "Health",
    icon: HeartPulse,
    needs: (p: Permissions) => p.settings,
    panel: () => <DiagnosticsPanel />,
  },
] as const

/** Settings sections: yours first, then what runs the server, for people allowed to change it. */
const SECTIONS = [
  { id: "you", title: "You" },
  { id: "soulseek", title: "Soulseek" },
  { id: "library", title: "Library" },
  { id: "server", title: "Server" },
] as const

type Group = (typeof GROUPS)[number]

/** Visible groups under their section's title, empty sections left out. */
function bySection(groups: readonly Group[]) {
  return SECTIONS.map((section) => ({ ...section, groups: groups.filter((g) => g.section === section.id) })).filter(
    (section) => section.groups.length > 0,
  )
}

function visibleGroups(permissions: Permissions) {
  return GROUPS.filter((group) => group.needs(permissions))
}

/**
 * Settings, grouped: a list to pick from on phones, a sidebar beside the group on
 * wider screens. The groups are ordered by how often people need them.
 */
export function SettingsPage({ section }: { section?: string }) {
  const me = useMe()
  const navigate = useNavigate()
  const groups = visibleGroups(me.permissions)
  // The library check used to be its own group.
  const wanted = section === "tidy" ? "library" : section
  const active = groups.find((group) => group.id === wanted)
  // Older links named the group in the hash (/settings#sharing); send them to its page.
  const legacy = !section && groups.find((group) => `#${group.id}` === window.location.hash)
  useEffect(() => {
    if (legacy) void navigate({ to: "/settings/$section", params: { section: legacy.id }, hash: "", replace: true })
  }, [legacy, navigate])

  const [back, setBack] = useState<Back>(null)
  // A section names where it was opened from: Settings, or the page a link was on.
  const up = useBack({ to: "/settings", label: "Settings" })
  // Phones: the list is its own screen, so a group can be opened and closed.
  if (!active) {
    return (
      <PageFrame title="Settings" wide>
        <div className="mt-group space-y-section pb-16 md:hidden">
          {bySection(groups).map((part) => (
            <section key={part.id}>
              <h2 className="type-footnote font-semibold text-muted-foreground">{part.title}</h2>
              <ul>
                {part.groups.map((group) => (
                  <li key={group.id} className="group">
                    <Link
                      to="/settings/$section"
                      params={{ section: group.id }}
                      className="flex items-center gap-4 rounded-xl outline-none hover:bg-accent/60 focus-visible:bg-accent/60"
                    >
                      <group.icon className="size-5 shrink-0 text-muted-foreground" strokeWidth={1.8} />
                      <span className="flex min-h-hit min-w-0 flex-1 items-center gap-2 border-b py-3 group-last:border-b-0">
                        <span className="flex-1 type-row-title">{group.title}</span>
                        <ChevronRight className="size-4 shrink-0 text-tertiary-foreground" />
                      </span>
                    </Link>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
        <div className="hidden md:block">
          <SettingsPane groups={groups} active={groups[0]} heading />
        </div>
      </PageFrame>
    )
  }

  return (
    <PageFrame
      title={active.title}
      wide
      backButton={
        // Wide screens list every section beside it instead.
        <button
          type="button"
          onClick={back ? back.go : up.go}
          className="-ml-2 mt-2 inline-flex min-h-11 max-w-full items-center gap-0.5 rounded-lg pr-2 type-body text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring md:hidden"
        >
          <ChevronLeft className="size-5 shrink-0" />
          <span className="truncate">{back?.label ?? up.label}</span>
        </button>
      }
    >
      <BackContext.Provider value={setBack}>
        <div className="mt-group pb-16 md:hidden">
          <active.panel />
        </div>
        <div className="hidden md:block">
          <SettingsPane groups={groups} active={active} />
        </div>
      </BackContext.Provider>
    </PageFrame>
  )
}

/** Wide screens: the groups down the side, the chosen one beside them. */
function SettingsPane({
  groups,
  active,
  heading,
}: {
  groups: readonly Group[]
  active: Group
  /** The page title already names the group when one is open. */
  heading?: boolean
}) {
  return (
    <div className="mt-group grid gap-section pb-24 lg:grid-cols-[220px_minmax(0,1fr)]">
      <nav aria-label="Settings" className="lg:sticky lg:top-6 lg:self-start">
        <div className="flex gap-1 overflow-x-auto [scrollbar-width:none] lg:block lg:space-y-4 lg:overflow-visible">
          {bySection(groups).map((part) => (
            <div key={part.id} className="contents lg:block">
              <h2 className="hidden px-3 pb-1 type-footnote font-semibold text-muted-foreground lg:block">{part.title}</h2>
              <ul className="contents lg:block lg:space-y-0.5">
                {part.groups.map((group) => (
                  <li key={group.id}>
                    <Link
                      to="/settings/$section"
                      params={{ section: group.id }}
                      aria-current={group.id === active.id ? "page" : undefined}
                      className={cn(
                        "flex items-center gap-3 rounded-xl px-3 py-2 type-body whitespace-nowrap text-muted-foreground outline-none transition-colors hover:bg-accent/60 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring",
                        group.id === active.id && "bg-accent text-foreground",
                      )}
                    >
                      <group.icon className="size-[18px] shrink-0" strokeWidth={1.8} />
                      {group.title}
                    </Link>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </nav>
      <div className="min-w-0">
        {heading && <h2 className="mb-group type-section">{active.title}</h2>}
        <active.panel />
      </div>
    </div>
  )
}

/** Naming, then what's added to each import. */
function LibraryGroup() {
  const me = useMe()
  return (
    <div className="space-y-section">
      {/* What's in the library first, then how imports are made. */}
      {(me.permissions.people || me.permissions.settings) && (
        <Part title="Storage">
          <StoragePanel />
        </Part>
      )}
      <Part title="Never played">
        <UnplayedPanel />
      </Part>
      {me.permissions.delete && (
        <Part title="Library check">
          <LibraryHealthPanel />
        </Part>
      )}
      {me.permissions.delete && (
        <Part title="Tags and covers">
          <LibraryTagsPanel />
        </Part>
      )}
      {me.permissions.delete && (
        <Part title="Split albums">
          <SplitAlbumsPanel />
        </Part>
      )}
      {me.permissions.approve && (
        <Part title="Upgrades">
          <UpgradesPanel />
        </Part>
      )}
      {me.permissions.settings && (
        <Part title="Lyrics and artwork">
          <ImportOptionsPanel editable />
        </Part>
      )}
      {me.permissions.settings && (
        <Part title="File naming">
          <NamingEditor editable />
        </Part>
      )}
    </div>
  )
}

/** The connections themselves, then how well other Soulseek users can reach this delune. */
function ConnectionsGroup() {
  return (
    <div className="space-y-section">
      <Connections />
      <Part title="Being found" hint="Other Soulseek users answering delune's searches, and reaching it to download.">
        <SoulseekAccount />
      </Part>
    </div>
  )
}

function OtherSourcesGroup() {
  return (
    <div className="space-y-section">
      <Part title="Where delune looks" hint="In order. Soulseek always comes first.">
        <Sources />
      </Part>
      <Part title="Fetch with your own downloader" hint="For links delune can't fetch itself. Off by default.">
        <ExternalSourcePanel />
      </Part>
    </div>
  )
}

function Part({ title, hint, children }: { title: string; hint?: string; children: React.ReactNode }) {
  return (
    <section>
      <h3 className={cn("type-headline", !hint && "mb-2")}>{title}</h3>
      {hint && <p className="mt-0.5 mb-4 max-w-[62ch] type-footnote text-muted-foreground">{hint}</p>}
      {children}
    </section>
  )
}

function Sources() {
  const sources = useQuery({ queryKey: ["sources"], queryFn: ({ signal }) => api.sources(signal) })
  if (sources.isError) return <LoadFailed error={sources.error} retry={() => void sources.refetch()} />
  if (!sources.data) return <SkeletonRows count={3} art="none" className="border-y" />
  const ordered = [...sources.data].sort((a, b) => (a.order ?? 99) - (b.order ?? 99))

  return (
    <ol className="divide-y border-y">
      {ordered.map((s) => (
        <li key={s.provider} className="flex min-h-hit items-center gap-4 py-3">
          <span className={cn("w-5 type-body tabular-nums", s.enabled ? "text-foreground" : "text-tertiary-foreground")}>
            {s.order ?? ""}
          </span>
          <span className={cn("flex-1 type-body", !s.enabled && "text-muted-foreground")}>{s.name}</span>
          {s.role === "peer-to-peer" ? (
            <span className="flex items-center gap-2 type-footnote text-q-lossless">
              <Lock className="size-3.5" /> Always searched first
            </span>
          ) : (
            <span className="type-footnote text-muted-foreground">Off, not available yet</span>
          )}
        </li>
      ))}
    </ol>
  )
}

function Connections() {
  const setup = useSetupStatus(true)
  if (setup.isError) return <LoadFailed error={setup.error} retry={() => void setup.refetch()} />
  if (!setup.data) return <SkeletonRows count={4} art="none" className="border-y" />
  return <ConnectionsForm status={setup.data} />
}

function SoulseekAccount() {
  const status = useSoulseekStatus()
  const { illumination, text, tone } = describeSoulseek(status.data, status.isError)
  return (
    <div className="flex items-center gap-4 border-y py-3">
      <Moon illumination={illumination} size={44} glow={tone === "good"} />
      <div>
        <p className={cn("type-body", tone === "bad" && "text-destructive")}>{text}</p>
        <p className="mt-1 type-footnote text-muted-foreground">
          {tone === "good"
            ? "Searches are rate-limited to keep the account in good standing."
            : "Add a Soulseek account under Connections. A new username is registered the first time it signs in."}
        </p>
        {status.data?.state === "online" && <Reachability status={status.data} />}
      </div>
    </div>
  )
}

/** Whether other Soulseek users can connect in, which brings more and faster results. */
function Reachability({ status }: { status: SoulseekStatus }) {
  const mapping = status.port_mapping
  const port = status.listen_port
  let text: string
  let good = false
  if (!port) {
    text = "delune isn't listening for other users, so only people it can reach itself will answer searches."
  } else if (status.reachable) {
    good = true
    text = `Port ${port} is open: other users have connected to delune directly.`
  } else if (mapping.state === "mapped") {
    text = `Your router forwards port ${port} to delune${mapping.external_ip ? ` at ${mapping.external_ip}` : ""}. Nobody has connected in yet.`
  } else {
    text = `Nobody has connected to port ${port} from the internet yet. If searches return few results, forward port ${port} on your router${mapping.state === "failed" ? "" : " or turn on automatic port forwarding under Sharing"}.`
  }
  return (
    <p className={cn("mt-2 type-footnote", good ? "text-q-lossless" : "text-muted-foreground")}>
      {text}
      {mapping.state === "failed" && mapping.message && (
        <span className="block text-destructive">Automatic port forwarding: {mapping.message}</span>
      )}
      {status.public_ip && (
        <span className="block text-muted-foreground">
          Soulseek sees you at {status.public_ip}. Behind a VPN, that should be the VPN's address.
        </span>
      )}
    </p>
  )
}

function AvatarPicker() {
  const me = useMe()
  const setAvatar = useSetAvatar()
  const input = useRef<HTMLInputElement>(null)
  return (
    <div className="flex flex-col items-center gap-2">
      <button
        type="button"
        onClick={() => input.current?.click()}
        className="group relative rounded-full outline-none focus-visible:ring-2 focus-visible:ring-ring"
        aria-label="Change profile picture"
        title="Change profile picture"
      >
        <Avatar name={me.username} src={avatarUrl(me.username, me.avatar)} className="size-14 type-section" />
        <span className="absolute inset-0 flex items-center justify-center rounded-full bg-black/50 text-white opacity-0 transition-opacity group-hover:opacity-100 [@media(hover:none)]:opacity-60">
          {setAvatar.isPending ? <Spinner className="size-5" /> : <Camera className="size-5" />}
        </span>
      </button>
      {me.avatar && (
        <Button variant="ghost" size="sm" onClick={() => setAvatar.mutate(null)}>
          Remove
        </Button>
      )}
      <input
        ref={input}
        type="file"
        accept="image/*"
        className="hidden"
        onChange={(e) => {
          const file = e.target.files?.[0]
          // Clear the input only once the picture has been read: clearing it first
          // can leave the browser unable to read the file.
          if (file) setAvatar.mutate(file, { onSettled: () => input.current && (input.current.value = "") })
        }}
      />
      {setAvatar.isError && (
        <p className="max-w-40 text-center type-footnote text-destructive">{setAvatar.error.message}</p>
      )}
    </div>
  )
}

function AppearancePicker() {
  const me = useMe()
  const set = useSetAppearance()
  const { theme, accent } = me.appearance
  return (
    <div className="space-y-6">
      <div role="radiogroup" aria-label="Theme" className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
        {THEMES.map((t) => (
          <button
            key={t.id}
            type="button"
            role="radio"
            aria-checked={theme === t.id}
            onClick={() => set.mutate({ theme: t.id, accent })}
            className={cn(
              "overflow-hidden rounded-2xl border text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
              theme === t.id ? "border-primary ring-1 ring-primary" : "hover:border-foreground/30",
            )}
          >
            <span className="flex h-16" aria-hidden>
              <span className="flex-1" style={{ background: t.swatch[0] }} />
              <span className="flex w-1/3 items-end justify-center pb-2" style={{ background: t.swatch[1] }}>
                <span
                  className="size-3 rounded-full"
                  style={{ background: ACCENTS.find((a) => a.id === accent)?.color }}
                />
              </span>
            </span>
            <span className="block px-3 py-2 type-footnote font-medium">{t.label}</span>
          </button>
        ))}
      </div>
      <div role="radiogroup" aria-label="Accent colour" className="flex max-w-md justify-between gap-1">
        {ACCENTS.map((a) => (
          <button
            key={a.id}
            type="button"
            role="radio"
            aria-checked={accent === a.id}
            onClick={() => set.mutate({ theme, accent: a.id })}
            className={cn(
              "group flex min-w-11 flex-col items-center gap-2 rounded-xl py-1 type-footnote transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
              accent === a.id ? "text-foreground" : "text-muted-foreground hover:text-foreground",
            )}
          >
            <span
              className={cn(
                "size-8 rounded-full ring-offset-[3px] ring-offset-background transition-shadow",
                accent === a.id ? "ring-2 ring-foreground" : "group-hover:ring-1 group-hover:ring-foreground/30",
              )}
              style={{ background: a.color }}
              aria-hidden
            />
            {a.label}
          </button>
        ))}
      </div>
      {set.isError && <p className="type-footnote text-destructive">{errorText(set.error)}</p>}
    </div>
  )
}

type ImportOptions = { lyrics: "off" | "sidecar" | "embed" | "both"; embed_cover: boolean }

const LYRICS_CHOICES: { value: ImportOptions["lyrics"]; label: string }[] = [
  { value: "sidecar", label: "Beside the track" },
  { value: "embed", label: "In the file" },
  { value: "both", label: "Both" },
  { value: "off", label: "Off" },
]

function ImportOptionsPanel({ editable }: { editable: boolean }) {
  const options = useQuery({
    queryKey: ["import-options"],
    queryFn: async () => {
      const res = await fetch("/api/v1/import-options")
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as ImportOptions
    },
  })
  const save = useAutosave({
    queryKey: ["import-options"],
    save: async (next: ImportOptions) => {
      const res = await fetch("/api/v1/import-options", {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(next),
      })
      if (!res.ok) throw await toApiError(res)
      return (await res.json()) as ImportOptions
    },
    optimistic: (_before: ImportOptions, next) => next,
  })
  if (options.isError) return <LoadFailed error={options.error} retry={() => void options.refetch()} />
  if (!options.data) return <SkeletonRows count={2} art="none" className="border-y" />
  const o = options.data
  return (
    <div className="divide-y border-y">
      <div className="flex items-center gap-4 py-3">
        <Mic2 className="size-5 shrink-0 text-muted-foreground" strokeWidth={1.8} />
        <span className="min-w-0 flex-1 type-body">Lyrics</span>
        <Choice
          value={o.lyrics}
          onChange={(lyrics) => save.save({ ...o, lyrics })}
          options={LYRICS_CHOICES}
          label="Lyrics"
          className="h-9"
          disabled={!editable}
        />
      </div>
      <label className={cn("flex items-center gap-4 py-3", editable && "cursor-pointer")}>
        <ImageIcon className="size-5 shrink-0 text-muted-foreground" strokeWidth={1.8} />
        <span className="min-w-0 flex-1 type-body">Cover art in each track</span>
        <Switch
          checked={o.embed_cover}
          disabled={!editable}
          onCheckedChange={(embed_cover) => save.save({ ...o, embed_cover })}
        />
      </label>
      <SaveError error={save.error} retry={save.retry} className="py-2" />
    </div>
  )
}

function AutomationSettingsPanel() {
  const { settings } = useAutomation()
  const save = useAutosave({
    queryKey: ["automation"],
    save: saveAutomation,
    optimistic: (_before: AutomationSettings, next) => next,
  })
  if (settings.isError) return <LoadFailed error={settings.error} retry={() => void settings.refetch()} />
  if (!settings.data) return <SkeletonRows count={3} art="none" className="border-y" />
  const s = settings.data
  const set = (patch: Partial<AutomationSettings>) => save.save({ ...s, ...patch })
  const row = (title: string, checked: boolean, onChange: (v: boolean) => void) => (
    <label className="flex min-h-hit cursor-pointer items-center gap-4 py-3">
      <span className="min-w-0 flex-1 type-body">{title}</span>
      <Switch checked={checked} onCheckedChange={onChange} />
    </label>
  )
  return (
    <div className="divide-y border-y">
      <div className="flex items-center gap-4 py-3">
        <span className="min-w-0 flex-1 type-body">Best copy</span>
        <Choice
          value={s.preferred_quality}
          onChange={(preferred_quality) => set({ preferred_quality })}
          options={PREFERRED_OPTIONS}
          label="Best copy"
          className="h-9"
        />
      </div>
      {row(
        "Quality upgrades",
        s.quality_upgrades,
        (quality_upgrades) => set({ quality_upgrades }),
      )}
      {s.quality_upgrades && (
        <div className="flex items-center gap-3 py-3 type-body">
          <span className="text-muted-foreground">Upgrade to</span>
          <Choice
            value={s.upgrade_to}
            onChange={(upgrade_to) => set({ upgrade_to })}
            options={UPGRADE_OPTIONS}
            label="Upgrade to"
            className="h-9"
          />
        </div>
      )}
      {row(
        "Download what it finds",
        s.auto_download,
        (auto_download) => set({ auto_download }),
      )}
      <SaveError error={save.error} retry={save.retry} className="py-2" />
    </div>
  )
}

function Account() {
  const me = useMe()
  const signOut = useSignOut()
  return (
    <div className="flex flex-wrap items-center gap-4">
      <AvatarPicker />
      <div className="min-w-0 flex-1">
        <p className="truncate type-headline">{me.username}</p>
        <p className="mt-0.5 type-footnote text-muted-foreground">
          {me.mode === "open"
            ? "Admin, no sign-in"
            : ROLE_LABELS[me.role]}
        </p>
      </div>
      {me.mode === "navidrome" && (
        <Button
          variant="outline"
          className="w-full sm:w-auto"
          onClick={() => signOut.mutate()}
          disabled={signOut.isPending}
        >
          <LogOut /> Sign out
        </Button>
      )}
      {me.mode === "navidrome" && <Devices />}
    </div>
  )
}

const QUALITY_OPTIONS = (Object.keys(MIN_QUALITY_LABELS) as MinQuality[]).map((value) => ({
  value,
  label: MIN_QUALITY_LABELS[value],
}))

/** One flat row per preference; the control says the rest. */
function PreferencesRows() {
  const me = useMe()
  const set = useSetPreferences()
  const preferences = me.preferences
  // Playlists are made in Navidrome, from what this person may get.
  const playlists = me.mode === "navidrome" && me.permissions.search && me.permissions.download
  const getting = me.permissions.download || me.permissions.request
  const explores = me.mode === "navidrome" && (me.permissions.search || me.permissions.request)
  if (!playlists && !getting && !explores) return null
  const sources = preferences.sources
  const setSources = (next: typeof sources) => set.mutate({ ...preferences, sources: next })
  const move = (from: number, to: number) => {
    const next = [...sources]
    const [moved] = next.splice(from, 1)
    next.splice(to, 0, moved)
    setSources(next)
  }

  return (
    <div className="mt-group">
      <div className="divide-y border-y">
        {playlists && (
          <label className="flex cursor-pointer items-center gap-4 py-3">
            <span className="min-w-0 flex-1 type-body">Auto-create playlists</span>
            <Switch
              checked={preferences.auto_playlists}
              onCheckedChange={(auto_playlists) => set.mutate({ ...preferences, auto_playlists })}
            />
          </label>
        )}
        {me.mode === "navidrome" && (me.permissions.search || me.permissions.request) && (
          <label className="flex cursor-pointer items-center gap-4 py-3">
            <span className="min-w-0 flex-1 type-body">Share what I play</span>
            <Switch
              checked={preferences.share_listening}
              onCheckedChange={(share_listening) => set.mutate({ ...preferences, share_listening })}
            />
          </label>
        )}
        {getting && (
          <div className="flex items-center gap-4 py-3">
            <span className="min-w-0 flex-1 type-body">Quality</span>
            <Choice
              value={preferences.quality}
              onChange={(quality) => set.mutate({ ...preferences, quality })}
              options={QUALITY_OPTIONS}
              label="Quality"
              className="h-9"
            />
          </div>
        )}
      </div>
      {getting && sources.length > 0 && (
        <section className="mt-section">
          <h3 className="type-headline">Sources</h3>
          <ol className="mt-1 divide-y">
            {sources.map((choice, i) => {
              const label = PROVIDER_NAMES[choice.source]
              return (
                <li key={choice.source} className="flex items-center gap-2 py-3">
                  <span className={cn("min-w-0 flex-1 type-body", !choice.enabled && "text-muted-foreground")}>
                    {label}
                  </span>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Move ${label} up`}
                    disabled={i === 0}
                    onClick={() => move(i, i - 1)}
                  >
                    <ArrowUp />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Move ${label} down`}
                    disabled={i === sources.length - 1}
                    onClick={() => move(i, i + 1)}
                  >
                    <ArrowDown />
                  </Button>
                  <Switch
                    className="ml-2"
                    aria-label={label}
                    checked={choice.enabled}
                    onCheckedChange={(enabled) =>
                      setSources(sources.map((c) => (c.source === choice.source ? { ...c, enabled } : c)))
                    }
                  />
                </li>
              )
            })}
          </ol>
        </section>
      )}
      <SaveError
        error={set.isError ? errorText(set.error) : null}
        retry={() => set.variables && set.mutate(set.variables)}
        className="mt-2"
      />
    </div>
  )
}

/** Delune's addresses and the trash. Server settings change them; people managers only look. */
function ServerSettingsPanel() {
  const me = useMe()
  const access = serverSettingsAccess(me)
  const settings = useQuery({
    queryKey: ["settings", "server"],
    queryFn: ({ signal }) => api.serverSettings(signal),
    enabled: access !== null,
  })
  if (!access) return null
  if (settings.isError) return <LoadFailed error={settings.error} retry={() => void settings.refetch()} />
  if (!settings.data) return <SkeletonRows count={4} art="none" className="border-y" />
  return <ServerForm saved={settings.data} editable={access === "edit"} />
}

const ADDRESS_FIELDS = [
  { key: "public_url", label: "delune", placeholder: "https://delune.example.com" },
  { key: "navidrome_url", label: "Navidrome", placeholder: "https://music.example.com" },
  { key: "ios_app_url", label: "iPhone app", placeholder: "https://testflight.apple.com/join/…" },
] as const

function ServerForm({ saved, editable }: { saved: ServerSettings; editable: boolean }) {
  // Each field saves when you leave it; the server answers with all of them.
  const save = useAutosave({
    queryKey: ["settings", "server"],
    save: api.setServerSettings,
    optimistic: (before: ServerSettings, update: ServerSettingsUpdate) => ({
      ...before,
      ...Object.fromEntries(Object.entries(update).filter(([, v]) => v !== null)),
    }),
  })
  const [last, setLast] = useState<string | null>(null)
  const commit = (key: keyof ServerSettingsUpdate, value: string | number) => {
    setLast(key)
    save.save({ public_url: null, navidrome_url: null, ios_app_url: null, trash_days: null, [key]: value })
  }
  const tick = (key: string) => <SavedTick at={last === key ? save.savedAt : 0} pending={last === key && save.pending} />

  return (
    <div>
      <div className="divide-y border-y">
        {ADDRESS_FIELDS.map(({ key, label, placeholder }) => {
          const locked = key === "public_url" && saved.public_url_locked
          return (
            <div key={key} className="flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:gap-4">
              <span className="min-w-0 type-body sm:w-32 sm:shrink-0">{label}</span>
              {editable && !locked ? (
                <CommitField
                  type="url"
                  inputMode="url"
                  aria-label={label}
                  placeholder={placeholder}
                  spellCheck={false}
                  value={saved[key] ?? ""}
                  onCommit={(value) => commit(key, value)}
                  className="h-9 pointer-coarse:h-11"
                  wrapClassName="sm:flex-1"
                  tick={tick(key)}
                />
              ) : (
                <span className="flex min-w-0 flex-1 items-center gap-2 type-body text-muted-foreground">
                  <span className="min-w-0 truncate">{saved[key] ?? "Not set"}</span>
                  {locked && (
                    <Lock className="size-3.5 shrink-0" aria-label="Set by DELUNE_PUBLIC_URL">
                      <title>Set by DELUNE_PUBLIC_URL</title>
                    </Lock>
                  )}
                </span>
              )}
            </div>
          )
        })}
        <div className="flex items-center gap-4 py-3">
          <span className="min-w-0 flex-1 type-body sm:w-32 sm:flex-none">Trash</span>
          {editable ? (
            <span className="flex items-center gap-2 type-body text-muted-foreground">
              <CommitField
                type="number"
                inputMode="numeric"
                min={1}
                max={365}
                aria-label="Days in the trash"
                value={String(saved.trash_days)}
                onCommit={(value) => {
                  const days = Math.round(Number(value))
                  if (Number.isFinite(days) && days >= 1) commit("trash_days", Math.min(days, 365))
                }}
                className="h-9 pointer-coarse:h-11 w-20 text-right tabular-nums"
              />
              days
              {tick("trash_days")}
            </span>
          ) : (
            <span className="type-body text-muted-foreground">{plural(saved.trash_days, "day")}</span>
          )}
        </div>
      </div>
      <SaveError error={save.error} retry={save.retry} className="mt-3" />
    </div>
  )
}

/** A settings panel whose data didn't load, with a way to try again. */
function LoadFailed({ error, retry }: { error: Error; retry: () => void }) {
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-2xl border border-destructive/30 bg-destructive/10 px-5 py-4">
      <p className="min-w-0 flex-1 type-body">{errorText(error)}</p>
      <Button variant="outline" size="sm" onClick={retry}>
        Try again
      </Button>
    </div>
  )
}

/** Where you're signed in. Folded away: most people never need it. */
function Devices() {
  const [open, setOpen] = useState(false)
  const client = useQueryClient()
  const devices = useQuery({ queryKey: ["devices"], queryFn: ({ signal }) => api.devices(signal) })
  const onDone = (next: SessionInfo[]) => client.setQueryData(["devices"], next)
  const one = useMutation({ meta: { quiet: true }, mutationFn: api.signOutDevice, onSuccess: onDone })
  const others = useMutation({ meta: { quiet: true }, mutationFn: api.signOutOtherDevices, onSuccess: onDone })
  if (!devices.data) return null
  const elsewhere = devices.data.filter((d) => !d.current).length
  return (
    <div className="w-full border-t pt-3">
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          className="flex min-w-0 flex-1 items-center gap-2 text-left type-footnote text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
        >
          <ChevronRight className={cn("size-4 transition-transform", open && "rotate-90")} />
          Signed in on {plural(devices.data.length, "device")}
        </button>
        {open && elsewhere > 0 && (
          <Button variant="ghost" size="sm" disabled={others.isPending} onClick={() => others.mutate()}>
            Sign out everywhere else
          </Button>
        )}
      </div>
      <ul className={cn("mt-2 space-y-1", !open && "hidden")}>
        {devices.data.map((device) => (
          <li key={device.id} className="flex items-center gap-3 rounded-lg py-2 type-footnote">
            <span className="min-w-0 flex-1 truncate">
              {device.device}
              <span className="text-muted-foreground">
                {device.current
                  ? ", this device"
                  : `, last used ${new Date(device.last_seen * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" })}`}
              </span>
            </span>
            {!device.current && (
              <Button variant="ghost" size="sm" disabled={one.isPending} onClick={() => one.mutate(device.id)}>
                Sign out
              </Button>
            )}
          </li>
        ))}
      </ul>
      {(one.isError || others.isError) && (
        <p className="mt-1 type-footnote text-destructive">{errorText(one.error ?? others.error)}</p>
      )}
    </div>
  )
}

/** Everyone in Navidrome, then what someone new gets. */
function PeopleSettings() {
  const me = useMe()
  const client = useQueryClient()
  const people = useQuery({ queryKey: ["people"], queryFn: ({ signal }) => api.people(signal) })
  const onSaved = (data: People) => client.setQueryData(["people"], data)
  const approval = useAutosave({
    queryKey: ["people"],
    save: api.setRequireApproval,
    optimistic: (before: People, require_approval: boolean) => ({ ...before, require_approval }),
  })
  const defaults = useMutation({
    meta: { quiet: true },
    mutationFn: (role: PresetRole) => api.setMemberDefaults(role, people.data?.defaults.quota ?? NO_QUOTA),
    onSuccess: (next) => client.setQueryData<People>(["people"], (old) => old && { ...old, defaults: next }),
  })
  const defaultQuota = useMutation({
    meta: { quiet: true },
    mutationFn: ({ current, quota }: { current: MemberDefaults; quota: Quota }) => api.setDefaultQuota(current, quota),
    onSuccess: (next) => client.setQueryData<People>(["people"], (old) => old && { ...old, defaults: next }),
  })
  const [open, setOpen] = useState<string | null>(null)
  const [inviting, setInviting] = useState(false)
  const setBack = useContext(BackContext)
  useEffect(() => {
    setBack(open ? { label: "People", go: () => setOpen(null) } : null)
    return () => setBack(null)
  }, [open, setBack])

  if (me.mode === "open") {
    return <p className="type-body text-muted-foreground">Connect Navidrome to add people.</p>
  }
  if (people.isError) return <LoadFailed error={people.error} retry={() => void people.refetch()} />
  if (!people.data) return <SkeletonRows count={4} art="avatar" />

  const person = open ? people.data.people.find((p) => p.username === open) : undefined
  if (person) {
    return (
      <PersonDetail
        person={person}
        onBack={() => setOpen(null)}
        onSaved={onSaved}
        requireApproval={people.data.require_approval}
      />
    )
  }

  const current = people.data.defaults
  const defaultOptions = PRESET_ROLES.filter((role) => mayPickRole(me, current.permissions, role)).map((role) => ({
    value: role as Role,
    label: ROLE_LABELS[role],
  }))
  if (!defaultOptions.some((o) => o.value === current.role)) {
    defaultOptions.push({ value: current.role, label: ROLE_LABELS[current.role] })
  }
  const error = defaults.error ?? defaultQuota.error

  return (
    <div>
      {mayInvite(me) && <InviteDialog open={inviting} onClose={() => setInviting(false)} />}
      <ul className="divide-y">
        {mayInvite(me) && (
          <li>
            <button
              type="button"
              onClick={() => setInviting(true)}
              className="flex w-full items-center gap-3 py-3 text-left type-body font-medium text-primary outline-none hover:bg-accent/40 focus-visible:bg-accent/40"
            >
              <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary">
                <UserPlus className="size-5" />
              </span>
              Invite
            </button>
          </li>
        )}
        {people.data.people.map((p) => (
          <li key={p.username}>
            <button
              type="button"
              onClick={() => setOpen(p.username)}
              className="flex w-full items-center gap-3 py-3 text-left outline-none hover:bg-accent/40 focus-visible:bg-accent/40"
            >
              <Avatar name={firstName(p)} src={avatarUrl(p.username, p.avatar)} className="size-10" />
              <span className="min-w-0 flex-1">
                <span className="block truncate type-body font-medium">{firstName(p)}</span>
                <span className="mt-0.5 block truncate type-footnote text-muted-foreground">{personLine(p)}</span>
              </span>
              <ChevronRight className="size-4 shrink-0 text-tertiary-foreground" />
            </button>
          </li>
        ))}
      </ul>

      <h3 className="mt-section mb-1 type-headline">New members</h3>
      <div className="divide-y border-y">
        <div className="flex items-center gap-4 py-3">
          <span className="min-w-0 flex-1 type-body">Role</span>
          <Choice
            value={current.role}
            onChange={(role) => {
              if (role !== "custom" && role !== "admin") defaults.mutate(role)
            }}
            options={defaultOptions}
            label="New members"
            className="h-9"
          />
        </div>
        <LimitRows
          quota={current.quota}
          onSave={(quota) => defaultQuota.mutate({ current, quota })}
          disabled={defaultQuota.isPending}
          who="New members"
        />
      </div>
      {me.permissions.settings && (
        <label className="mt-group flex cursor-pointer items-center gap-4 border-y py-3">
          <span className="min-w-0 flex-1 type-body">Imports need approval</span>
          <Switch checked={people.data.require_approval} onCheckedChange={(checked) => approval.save(checked)} />
        </label>
      )}
      <SaveError error={approval.error} retry={approval.retry} className="mt-2" />
      {error && <p className="mt-2 type-footnote text-destructive">{errorText(error)}</p>}
    </div>
  )
}

type PresetRole = Exclude<Role, "admin" | "custom">
const PRESET_ROLES: readonly PresetRole[] = ["manager", "member", "listener"]
const NO_QUOTA = { albums_per_day: null, at_once: null }

/** One person: their role, the nine switches, and signing them out or removing them. */
function PersonDetail({
  person,
  onBack,
  onSaved,
  requireApproval,
}: {
  person: Person
  onBack: () => void
  onSaved: (data: People) => void
  requireApproval: boolean
}) {
  const me = useMe()
  const name = firstName(person)
  const self = person.username === me.username
  const editable = mayEdit(me, person)
  // Only Navidrome admins change who is one, and never themselves.
  const adminControl = me.admin && !self && me.mode === "navidrome"
  const [confirm, setConfirm] = useState<{ kind: "make-admin" } | { kind: "demote"; role: PresetRole } | null>(
    null,
  )
  const saved = { meta: { quiet: true }, onSuccess: onSaved }
  const setRole = useMutation({ ...saved, mutationFn: (role: PresetRole) => api.setRole(person.username, role) })
  const setPermissions = useAutosave({
    queryKey: ["people"],
    save: (next: Permissions) => api.setPermissions(person.username, next),
    optimistic: (before: People, permissions: Permissions) => ({
      ...before,
      people: before.people.map((p) => (p.username === person.username ? { ...p, permissions } : p)),
    }),
  })
  const setAdmin = useMutation({
    ...saved,
    mutationFn: async (change: { admin: true } | { admin: false; role: PresetRole }) => {
      const after = await api.setNavidromeAdmin(person.username, change.admin)
      return change.admin ? after : api.setRole(person.username, change.role)
    },
  })
  const signOut = useMutation({ ...saved, mutationFn: () => api.signOutPerson(person.username) })
  const setQuota = useMutation({ ...saved, mutationFn: (quota: Quota) => api.setQuota(person.username, quota) })
  const [resetting, setResetting] = useState(false)
  const canReset = mayResetPassword(me, person)
  // Removing someone is Mail's delete: they leave the list at once, Undo for six seconds, and
  // Navidrome hears when the toast goes.
  const remove = useUndoableRemoval(
    {
      queryKey: ["people"],
      remove: (username: string) => api.removePerson(username),
      drop: (data: People, username: string) => ({ ...data, people: data.people.filter((p) => p.username !== username) }),
    },
    `Removed ${name}`,
  )
  const busy = setRole.isPending || setAdmin.isPending
  const error = setRole.error ?? setAdmin.error ?? signOut.error ?? setQuota.error

  const roles: { value: Role; label: string }[] = [
    ...(person.admin || adminControl ? [{ value: "admin" as Role, label: ROLE_LABELS.admin }] : []),
    ...PRESET_ROLES.filter((role) => person.admin || mayPickRole(me, person.permissions, role)).map((role) => ({
      value: role as Role,
      label: ROLE_LABELS[role],
    })),
    ...(person.role === "custom" ? [{ value: "custom" as Role, label: ROLE_LABELS.custom }] : []),
  ]
  const pickRole = (role: Role) => {
    if (role === person.role || role === "custom") return
    if (role === "admin") setConfirm({ kind: "make-admin" })
    else if (person.admin) setConfirm({ kind: "demote", role })
    else setRole.mutate(role)
  }
  const canSignOut = person.sessions > 0 && !self && (me.admin || editable)

  return (
    <div>
      {/* Phones go back through the page's own link. */}
      <Button variant="ghost" size="sm" onClick={onBack} className="-mt-1 mb-2 -ml-2 hidden text-muted-foreground md:inline-flex">
        <ChevronLeft /> People
      </Button>
      {/* Their photo on the leading edge with who they are beside it, as on iPhone and an Apple Account page. */}
      <div className="flex items-center gap-4">
        <Avatar name={name} src={avatarUrl(person.username, person.avatar)} className="size-18 type-title" />
        <div className="min-w-0">
          <h3 className="truncate type-section">{person.name?.trim() || person.username}</h3>
          <p className="truncate type-footnote text-muted-foreground">
            {person.last_login ? `${person.username}, signed in ${formatAgo(person.last_login)}` : "Not signed in yet"}
          </p>
        </div>
      </div>

      <div className="mt-group divide-y border-y">
        <div className="flex items-center gap-4 py-3">
          <span className="min-w-0 flex-1 type-body">Role</span>
          <Choice
            value={person.role}
            onChange={pickRole}
            options={roles}
            label={`${name}'s role`}
            className="h-9"
            disabled={busy || !(editable || (adminControl && (person.admin || roles.length > 1)))}
          />
        </div>
        <StorageRow username={person.username} />
      </div>

      {!person.admin && (
        <>
          <h3 className="mt-section mb-1 type-headline">Limits</h3>
          <div className="divide-y border-y">
            <LimitRows
              quota={person.quota}
              onSave={(quota) => setQuota.mutate(quota)}
              disabled={busy || setQuota.isPending || !mayEditQuota(me, person)}
              who={name}
              today={person.albums_today}
              active={person.active}
            />
          </div>
        </>
      )}

      <h3 className="mt-section mb-1 type-headline">{name} can</h3>
      <div className="divide-y border-y">
        {PERMISSION_LABELS.map(({ key, label }) => (
          <label
            key={key}
            className={cn(
              "flex items-center gap-4 py-3",
              editable && mayGrant(me, key) && "cursor-pointer",
              key === "skip_approval" && !requireApproval && "opacity-60",
            )}
          >
            <span className="min-w-0 flex-1 type-body">{label}</span>
            <Switch
              checked={person.permissions[key]}
              disabled={busy || !editable || !mayGrant(me, key)}
              onCheckedChange={(on) => setPermissions.save({ ...person.permissions, [key]: on })}
            />
          </label>
        ))}
      </div>
      <SaveError error={setPermissions.error} retry={setPermissions.retry} className="mt-2" />

      {confirm?.kind === "make-admin" && (
        <ConfirmStrip
          className="mt-4 rounded-xl"
          question={`Make ${name} an admin?`}
          action="Make admin"
          cancel="Not now"
          onCancel={() => setConfirm(null)}
          onConfirm={() => {
            setConfirm(null)
            setAdmin.mutate({ admin: true })
          }}
        />
      )}
      {confirm?.kind === "demote" && (
        <ConfirmStrip
          className="mt-4 rounded-xl"
          question={`Stop ${name} being an admin?`}
          action={`Make ${ROLE_LABELS[confirm.role].toLowerCase()}`}
          cancel="Not now"
          onCancel={() => setConfirm(null)}
          onConfirm={() => {
            const role = confirm.role
            setConfirm(null)
            setAdmin.mutate({ admin: false, role })
          }}
        />
      )}

      {(canSignOut || adminControl || canReset) && (
        <div className="mt-section divide-y border-y">
          {canReset && (
            <ActionRow icon={KeyRound} onClick={() => setResetting(true)}>
              Reset password
            </ActionRow>
          )}
          {canSignOut && (
            <ActionRow icon={LogOut} disabled={signOut.isPending} onClick={() => signOut.mutate()}>
              Sign out everywhere
            </ActionRow>
          )}
          {adminControl && (
            <ActionRow
              icon={UserMinus}
              destructive
              disabled={busy}
              onClick={() => {
                onBack()
                remove(person.username)
              }}
            >
              Remove from Navidrome
            </ActionRow>
          )}
        </div>
      )}
      {canReset && <ResetPasswordDialog person={person} open={resetting} onClose={() => setResetting(false)} />}
      {error && <p className="mt-3 type-footnote text-destructive">{errorText(error)}</p>}
    </div>
  )
}

/** A flat row that does something, as on iPhone: icon, verb, nothing else. */
function ActionRow({
  icon: Icon,
  destructive,
  disabled,
  onClick,
  children,
}: {
  icon: typeof KeyRound
  destructive?: boolean
  disabled?: boolean
  onClick: () => void
  children: React.ReactNode
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={cn(
        "flex w-full items-center gap-4 py-3 text-left type-body outline-none hover:bg-accent/40 focus-visible:bg-accent/40 disabled:opacity-50",
        destructive ? "text-destructive" : "text-foreground",
      )}
    >
      <Icon className={cn("size-5 shrink-0", !destructive && "text-muted-foreground")} strokeWidth={1.8} />
      {children}
    </button>
  )
}

/**
 * Someone's two limits as flat rows: new albums a day, and albums on the way at once.
 * Steps save after a short pause, so a run of taps is one change.
 */
function LimitRows({
  quota,
  onSave,
  disabled,
  who,
  today,
  active,
}: {
  quota: Quota
  onSave: (quota: Quota) => void
  disabled: boolean
  /** For screen readers: whose limits these are. */
  who: string
  today?: number
  active?: number
}) {
  const [draft, setDraft] = useState<Quota | null>(null)
  const pending = useRef<{ timer: number; quota: Quota; save: (quota: Quota) => void } | null>(null)
  const shown = draft ?? quota
  const change = (next: Quota) => {
    setDraft(next)
    if (pending.current) window.clearTimeout(pending.current.timer)
    const timer = window.setTimeout(() => {
      pending.current = null
      onSave(next)
      setDraft(null)
    }, 500)
    pending.current = { timer, quota: next, save: onSave }
  }
  // Leaving mid-pause still saves the last step.
  useEffect(
    () => () => {
      const last = pending.current
      if (!last) return
      window.clearTimeout(last.timer)
      last.save(last.quota)
    },
    [],
  )
  const row = (key: QuotaKey, title: string, now: number | undefined, nowLabel: string) => {
    const value = shown[key]
    return (
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
        <span className="min-w-0 flex-1 type-body whitespace-nowrap">
          {title}
          {now !== undefined && now > 0 && <span className="ml-2 text-muted-foreground">{now} {nowLabel}</span>}
        </span>
        <span className="flex items-center gap-1">
          <Button
            variant="outline"
            size="icon-sm"
            aria-label={`${who}: fewer`}
            disabled={disabled || value === null || value <= 1}
            onClick={() => change({ ...shown, [key]: stepQuota(value, key, -1) })}
          >
            <Minus />
          </Button>
          <span className="min-w-[5.5rem] text-center type-body tabular-nums" aria-live="polite">
            {quotaLabel(value, key)}
          </span>
          <Button
            variant="outline"
            size="icon-sm"
            aria-label={`${who}: more`}
            disabled={disabled || (value !== null && value >= 999)}
            onClick={() => change({ ...shown, [key]: stepQuota(value, key, 1) })}
          >
            <Plus />
          </Button>
          {/* Hidden rather than gone when there's no limit, so the rows line up. */}
          <Button
            variant="ghost"
            size="sm"
            disabled={disabled || value === null}
            className={cn(value === null && "invisible")}
            onClick={() => change({ ...shown, [key]: null })}
          >
            No limit
          </Button>
        </span>
      </div>
    )
  }
  return (
    <>
      {row("albums_per_day", "Albums", today, "today")}
      {row("at_once", "On the way", active, "now")}
    </>
  )
}
