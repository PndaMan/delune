import { Link, Outlet, useNavigate, useRouterState } from "@tanstack/react-router"
import { ArrowRight, Star, X } from "lucide-react"
import { useState } from "react"

import { FavouriteStar } from "@/components/favourite-star"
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
      "relative flex h-10 items-center gap-2 rounded-xl px-4 text-[14.5px] transition-colors",
      active ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground",
    )
  return (
    <nav
      aria-label="Soulseek"
      className="-mx-1 flex gap-1 overflow-x-auto rounded-2xl border bg-card/50 p-1 [scrollbar-width:none]"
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

/** This delune on the network: what it shares and what has moved. */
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
    ["Downloaded", formatBytes(s.downloaded_bytes)],
    ["Uploaded", formatBytes(s.uploaded_bytes)],
    ...(s.distributed_children ? [["Relaying searches to", plural(s.distributed_children, "client")]] : []),
  ]
  return (
    <dl
      className={cn(
        "mb-10 grid grid-cols-2 gap-px overflow-hidden rounded-2xl border bg-border",
        items.length > 5 ? "sm:grid-cols-6" : "sm:grid-cols-5",
      )}
    >
      {items.map(([label, value]) => (
        <div key={label} className="bg-card/80 px-4 py-3">
          <dt className="text-[12.5px] text-muted-foreground">{label}</dt>
          <dd className="mt-0.5 truncate text-[15px]">{value}</dd>
        </div>
      ))}
    </dl>
  )
}

/** People starred from their profile: their shares are kept, so these open straight away. */
function Favourites({ onOpen }: { onOpen: (username: string) => void }) {
  const favourites = useFavourites()
  const list = favourites.data ?? []
  if (!list.length) return null
  return (
    <section className="mt-12">
      <h2 className="flex items-center gap-2 type-title text-[19px]">
        <Star className="size-[18px] fill-yellow-400 text-yellow-400" strokeWidth={1.8} /> Favourites
      </h2>
      <ul className="mt-4 grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
        {list.map((f) => (
          <li
            key={f.username}
            className="flex items-center rounded-xl border bg-card/50 transition-colors hover:bg-accent/60"
          >
            <button
              type="button"
              onClick={() => onOpen(f.username)}
              className="flex min-w-0 flex-1 items-center gap-3 px-4 py-3 text-left outline-none"
            >
              <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-yellow-400/15 font-semibold text-yellow-400">
                {initial(f.username)}
              </span>
              <span className="min-w-0">
                <span className="block truncate text-[15px]">{f.username}</span>
                <span className="block truncate text-[12.5px] text-muted-foreground">
                  {f.saved_at ? `${f.files.toLocaleString()} files` : "Saving their shares…"}
                </span>
              </span>
            </button>
            <FavouriteStar username={f.username} className="mr-2 size-9 border-transparent bg-transparent" />
          </li>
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
    return (
      <p className="max-w-[60ch] pb-24 text-[15px] text-muted-foreground">
        Browsing other people's shares needs search access. Ask whoever runs delune to turn it on for you.
      </p>
    )
  }
  return (
    <div className="pb-24">
      <Stats />
      <p className="max-w-[60ch] text-[15px] text-muted-foreground">
        Look someone up to see their profile and browse everything they share. Any folder opens like a search result,
        ready to download.
      </p>

      <form
        className="mt-8 flex max-w-xl gap-2"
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
        <section className="mt-12">
          <h2 className="type-title text-[19px]">Recently browsed</h2>
          <ul className="mt-4 grid gap-2 sm:grid-cols-2">
            {recent.map((username) => (
              <li
                key={username}
                className="flex items-center rounded-xl border bg-card/50 transition-colors hover:bg-accent/60"
              >
                <button
                  type="button"
                  onClick={() => browse(username)}
                  className="flex min-w-0 flex-1 items-center gap-3 px-4 py-3 text-left"
                >
                  <span className="flex size-9 items-center justify-center rounded-full bg-primary/15 font-semibold text-primary">
                    {initial(username)}
                  </span>
                  <span className="truncate text-[15px]">{username}</span>
                </button>
                <button
                  type="button"
                  onClick={() => forget(username)}
                  aria-label={`Forget ${username}`}
                  className="mr-2 rounded-md p-2 text-muted-foreground/60 hover:text-foreground"
                >
                  <X className="size-4" />
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  )
}
