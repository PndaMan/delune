import { useNavigate } from "@tanstack/react-router"
import {
  Bell,
  BookOpen,
  CheckCheck,
  CircleAlert,
  CircleArrowUp,
  CircleCheck,
  Disc3,
  Inbox,
  LoaderCircle,
  ListChecks,
  ListMusic,
  MessageSquarePlus,
  ServerCrash,
  Sparkles,
  Ticket,
  X,
} from "lucide-react"

import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { mayGetFree, useGetFree, useHunts } from "@/lib/hunts"
import { type Notification, type NotificationKind, useClearNotifications, useMarkRead, useNotifications } from "@/lib/notifications"
import { useMe } from "@/lib/session"
import { cn } from "@/lib/utils"

const ICONS: Record<NotificationKind, typeof Bell> = {
  "request-new": MessageSquarePlus,
  "request-approved": CircleCheck,
  "request-declined": X,
  "review-ready": Inbox,
  "download-failed": CircleAlert,
  imported: CircleCheck,
  "new-release": Sparkles,
  "pick-a-copy": ListChecks,
  "server-problem": ServerCrash,
  "playlist-done": ListMusic,
  "free-flac": Disc3,
  concert: Ticket,
  "diary-added": BookOpen,
  "upgrade-found": CircleArrowUp,
}

function ago(at: number) {
  const minutes = Math.round((Date.now() / 1000 - at) / 60)
  if (minutes < 1) return "just now"
  if (minutes < 60) return `${minutes} min ago`
  const hours = Math.round(minutes / 60)
  if (hours < 24) return `${hours} h ago`
  return new Date(at * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" })
}

/** A bell with the unread count; opening it lists what happened. */
export function NotificationsButton({ side = "right", className }: { side?: "right" | "bottom"; className?: string }) {
  const navigate = useNavigate()
  const notifications = useNotifications()
  const markRead = useMarkRead()
  const clear = useClearNotifications()
  const unread = notifications.data?.unread ?? 0
  const items = notifications.data?.items ?? []

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        aria-label={unread ? `Notifications, ${unread} unread` : "Notifications"}
        className={cn(
          "relative flex size-11 items-center justify-center rounded-xl text-muted-foreground outline-none transition-colors hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring",
          className,
        )}
      >
        <Bell className="size-[19px]" strokeWidth={1.8} />
        {unread > 0 && (
          <span className="absolute top-1.5 right-1.5 flex h-[18px] min-w-[18px] items-center justify-center rounded-full bg-primary px-1 type-caption font-semibold text-primary-foreground">
            {unread > 99 ? "99+" : unread}
          </span>
        )}
      </DropdownMenuTrigger>
      <DropdownMenuContent side={side} align="end" sideOffset={12} className="w-[min(22rem,calc(100vw-2rem))] p-0">
        <div className="flex items-center gap-2 border-b px-4 py-3">
          <p className="flex-1 type-body font-semibold">Notifications</p>
          {unread > 0 && (
            <Button variant="ghost" size="sm" onClick={() => markRead.mutate(undefined)}>
              <CheckCheck /> Mark all read
            </Button>
          )}
          {items.length > 0 && unread === 0 && (
            <Button variant="ghost" size="sm" onClick={() => clear.mutate()}>
              Clear all
            </Button>
          )}
        </div>
        <div className="max-h-[min(28rem,70vh)] overflow-y-auto p-1.5">
          {items.length === 0 ? (
            <p className="px-3 py-6 text-center type-detail text-muted-foreground">
              All quiet
            </p>
          ) : (
            items.map((n) => {
              const Icon = ICONS[n.kind]
              return (
                <DropdownMenuItem
                  key={n.id}
                  onClick={() => {
                    if (!n.read) markRead.mutate([n.id])
                    if (n.link) void navigate({ to: n.link })
                  }}
                  className="items-start gap-3 rounded-lg px-2.5 py-2.5"
                >
                  <Icon
                    className={cn(
                      "mt-0.5 size-4 shrink-0",
                      n.kind === "download-failed" || n.kind === "request-declined"
                        ? "text-destructive"
                        : "text-muted-foreground",
                    )}
                  />
                  {/* As on the iPhone: what happened leads, the time sits on its right. */}
                  <span className="min-w-0 flex-1">
                    <span className="flex items-baseline gap-2">
                      <span
                        className={cn(
                          "min-w-0 flex-1 type-detail leading-snug",
                          n.read ? "text-muted-foreground" : "font-medium",
                        )}
                      >
                        {n.title}
                      </span>
                      <span className="shrink-0 type-footnote text-muted-foreground tabular-nums">{ago(n.at)}</span>
                    </span>
                    {n.detail && <span className="mt-0.5 block truncate type-footnote text-muted-foreground">{n.detail}</span>}
                  </span>
                  {n.kind === "free-flac" && n.hunt ? (
                    <FreeGet notification={n} onDone={() => !n.read && markRead.mutate([n.id])} />
                  ) : (
                    !n.read && <span className="mt-1.5 size-2 shrink-0 rounded-full bg-primary" aria-label="Unread" />
                  )}
                </DropdownMenuItem>
              )
            })
          )}
        </div>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** Get, on a free FLAC's notification, while that copy is still on offer to you. */
function FreeGet({ notification, onDone }: { notification: Notification; onDone: () => void }) {
  const me = useMe()
  const hunts = useHunts()
  const getFree = useGetFree()
  const hunt = hunts.data?.find((h) => h.id === notification.hunt)
  const offered = hunt?.free_offer?.source === "internet-archive" && mayGetFree(me, hunt)
  if (!offered && !getFree.isPending) {
    return notification.read ? null : <span className="mt-1.5 size-2 shrink-0 rounded-full bg-primary" aria-label="Unread" />
  }
  return (
    <Button
      size="sm"
      variant="outline"
      className="self-center"
      disabled={getFree.isPending}
      onClick={(event) => {
        event.stopPropagation()
        event.preventDefault()
        if (hunt) getFree.mutate(hunt.id, { onSuccess: onDone })
      }}
    >
      {getFree.isPending && <LoaderCircle className="animate-spin" />} Get
    </Button>
  )
}
