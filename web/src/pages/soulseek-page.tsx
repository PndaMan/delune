import { Link, Outlet, useNavigate, useRouterState } from "@tanstack/react-router"
import { ArrowRight, LoaderCircle, X } from "lucide-react"
import { useState } from "react"

import { EmptyState } from "@/components/empty-state"
import { FavouriteStar } from "@/components/favourite-star"
import { Moon } from "@/components/moon"
import { describeSoulseek, useSoulseekStatus } from "@/components/soulseek-indicator"
import { BlockedList, SharingBar } from "@/components/sharing-bar"
import { Button } from "@/components/ui/button"
import { useChatEvents, useChatOverview } from "@/lib/chat"
import { useFavourites } from "@/lib/favourites"
import { formatBytes, plural } from "@/lib/format"
import { useRecentList } from "@/lib/recent"
import { useSoulseekStats } from "@/lib/sharing"
import { initial, useMe } from "@/lib/session"
import { cn } from "@/lib/utils"

/**
 * The Soulseek network beyond search: people and their shares, and, for the people
 * who may use delune's account, messages, rooms and uploads.
 */
export function SoulseekLayout() {
  const me = useMe()
  const path = useRouterState({ select: (s) => s.location.pathname })
  // Chat fills the window and scrolls inside; everything else scrolls the page.
  const fill = /^\/soulseek\/(messages|rooms)/.test(path)

  return (
    <div
      className={cn(
        "mx-auto flex w-full max-w-[1200px] flex-col px-4 sm:px-10",
        // Exactly the screen between the app's own bars, so the message box sits above the nav.
        fill && "h-[calc(100dvh-var(--chrome-top)-var(--chrome-bottom))] md:h-dvh",
      )}
    >
      <header className="flex shrink-0 flex-wrap items-end justify-between gap-x-8 gap-y-3 pt-8 pb-5 sm:pt-12">
        <h1 className="type-display text-[40px] sm:text-[44px]">Soulseek</h1>
        {me.permissions.soulseek && <Tabs />}
      </header>
      {!fill && <SharingBar />}
      <div className={cn("flex min-h-0 flex-col", fill && "flex-1")}>
        <Outlet />
      </div>
    </div>
  )
}

function Tabs() {
  useChatEvents()
  const overview = useChatOverview()
  const path = useRouterState({ select: (s) => s.location.pathname })
  const unreadMessages = overview.data?.conversations.reduce((n, c) => n + c.unread, 0) ?? 0
  const unreadRooms = overview.data?.rooms.reduce((n, r) => n + r.unread, 0) ?? 0
  const section = path.startsWith("/soulseek/messages")
    ? "messages"
    : path.startsWith("/soulseek/rooms")
      ? "rooms"
      : path.startsWith("/soulseek/uploads")
        ? "uploads"
        : "people"
  const tab = (active: boolean) =>
    cn(
      "relative flex h-10 flex-1 items-center justify-center gap-1.5 rounded-xl px-2 text-[14.5px] whitespace-nowrap transition-colors sm:flex-none sm:px-4",
      active ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground",
    )
  return (
    <nav
      aria-label="Soulseek"
      className="flex w-full gap-0.5 rounded-2xl border bg-card/50 p-1 sm:w-auto sm:gap-1"
    >
      <Link
        to="/soulseek"
        className={tab(section === "people")}
        aria-current={section === "people" ? "page" : undefined}
      >
        People
      </Link>
      <Link
        to="/soulseek/messages"
        className={tab(section === "messages")}
        aria-current={section === "messages" ? "page" : undefined}
      >
        Messages {unreadMessages > 0 && <Count n={unreadMessages} />}
      </Link>
      <Link
        to="/soulseek/rooms"
        className={tab(section === "rooms")}
        aria-current={section === "rooms" ? "page" : undefined}
      >
        Rooms {unreadRooms > 0 && <Count n={unreadRooms} />}
      </Link>
      <Link
        to="/soulseek/uploads"
        className={tab(section === "uploads")}
        aria-current={section === "uploads" ? "page" : undefined}
      >
        Uploads
      </Link>
    </nav>
  )
}

function Count({ n }: { n: number }) {
  return (
    <span className="min-w-5 rounded-full bg-primary px-1.5 text-center text-[11.5px] leading-5 font-semibold text-primary-foreground">
      {n > 99 ? "99+" : n}
    </span>
  )
}

/** Who delune is on the network: its name when connected, what's wrong when not. */
function Connection() {
  const status = useSoulseekStatus()
  const { illumination, text, tone } = describeSoulseek(status.data, status.isError)
  const online = status.data?.state === "online"
  return (
    <p className="mb-6 flex items-center gap-3 text-[16px]">
      <Moon illumination={illumination} size={26} glow={online} className={cn(tone === "wait" && "animate-pulse")} />
      <span className={cn("truncate", tone === "bad" ? "text-destructive" : online ? "font-medium" : "text-muted-foreground")}>
        {online ? status.data?.username : text}
      </span>
    </p>
  )
}

/** What this delune shares and what has moved, as plain rows under everything else. */
function Stats() {
  const stats = useSoulseekStats()
  if (!stats.data) return null
  const s = stats.data
  const items = [
    ["Sharing", s.shared_files ? `${s.shared_files.toLocaleString()} files` : "Nothing yet"],
    [
      "Uploading",
      s.uploads_running || s.uploads_waiting ? `${s.uploads_running} now, ${s.uploads_waiting} waiting` : "Idle",
    ],
    ["Downloading", s.downloads_running ? plural(s.downloads_running, "release") : "Idle"],
    ["Sent", formatBytes(s.uploaded_bytes)],
    ["Received", formatBytes(s.downloaded_bytes)],
  ]
  return (
    <dl className="mt-12 max-w-xl">
      {items.map(([label, value]) => (
        <div key={label} className="flex items-baseline justify-between gap-4 border-b py-3 last:border-b-0">
          <dt className="text-[15px] text-muted-foreground">{label}</dt>
          <dd className="truncate text-[15px] tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  )
}

/** A person as a flat row: their initial, their name, and what's at the end. */
function PersonRow({
  username,
  detail,
  tint = "primary",
  onOpen,
  trailing,
}: {
  username: string
  detail?: React.ReactNode
  tint?: "primary" | "star"
  onOpen: () => void
  trailing: React.ReactNode
}) {
  return (
    <li className="flex items-center rounded-xl transition-colors hover:bg-accent/50">
      <button
        type="button"
        onClick={onOpen}
        className="flex min-w-0 flex-1 items-center gap-3 py-2.5 pr-2 pl-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        <span
          className={cn(
            "flex size-10 shrink-0 items-center justify-center rounded-full font-semibold",
            tint === "star" ? "bg-yellow-400/15 text-yellow-400" : "bg-primary/15 text-primary",
          )}
        >
          {initial(username)}
        </span>
        <span className="min-w-0 flex-1 truncate text-[15.5px]">{username}</span>
        {detail && <span className="shrink-0 text-[13px] text-muted-foreground tabular-nums">{detail}</span>}
      </button>
      {trailing}
    </li>
  )
}

/** People starred from their profile: their shares are kept, so these open straight away. */
function Favourites({ onOpen }: { onOpen: (username: string) => void }) {
  const favourites = useFavourites()
  const list = favourites.data ?? []
  if (!list.length) return null
  return (
    <section className="mt-10 max-w-xl">
      <h2 className="type-title text-[19px]">Favourites</h2>
      <ul className="mt-2">
        {list.map((f) => (
          <PersonRow
            key={f.username}
            username={f.username}
            tint="star"
            onOpen={() => onOpen(f.username)}
            detail={
              f.saved_at ? (
                `${f.files.toLocaleString()} files`
              ) : (
                <LoaderCircle className="size-3.5 animate-spin" aria-label="Saving their shares" />
              )
            }
            trailing={<FavouriteStar username={f.username} className="size-10 border-transparent bg-transparent" />}
          />
        ))}
      </ul>
    </section>
  )
}

/** Look someone up to browse their shares. */
export function PeopleTab() {
  const me = useMe()
  const navigate = useNavigate()
  const [name, setName] = useState("")
  const { recent, forget } = useRecentList("delune.recent-users")
  const browse = (username: string) => void navigate({ to: "/soulseek/users/$username", params: { username } })

  if (!me.permissions.search) {
    return <EmptyState illumination={0.1} title="No access" className="pb-24" />
  }
  return (
    <div className="pb-24">
      <Connection />
      <form
        className="flex max-w-xl gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          if (name.trim()) browse(name.trim())
        }}
      >
        <label className="min-w-0 flex-1">
          <span className="sr-only">Soulseek username</span>
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Soulseek username"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            className="h-12 w-full rounded-xl border bg-card/70 px-4 text-[16px] outline-none focus:border-primary/50"
          />
        </label>
        <Button type="submit" size="lg" className="h-12 rounded-xl px-5" disabled={!name.trim()}>
          Browse <ArrowRight />
        </Button>
      </form>

      <Favourites onOpen={browse} />

      {recent.length > 0 && (
        <section className="mt-10 max-w-xl">
          <h2 className="type-title text-[19px]">Recently browsed</h2>
          <ul className="mt-2">
            {recent.map((username) => (
              <PersonRow
                key={username}
                username={username}
                onOpen={() => browse(username)}
                trailing={
                  <button
                    type="button"
                    onClick={() => forget(username)}
                    aria-label={`Forget ${username}`}
                    className="flex size-10 items-center justify-center rounded-md text-muted-foreground/60 hover:text-foreground"
                  >
                    <X className="size-4" />
                  </button>
                }
              />
            ))}
          </ul>
        </section>
      )}

      <BlockedList />

      <Stats />
    </div>
  )
}
