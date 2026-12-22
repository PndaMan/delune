import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { ChevronLeft, LogOut, MessageSquarePlus, RefreshCw, Users } from "lucide-react"
import { useEffect, useMemo, useState } from "react"

import { SkeletonRows } from "@/components/ui/skeleton"
import { FIELD, Input } from "@/components/ui/input"
import { ChatThread } from "@/components/chat-thread"
import { EmptyLine, EmptyState, ErrorState, SectionError } from "@/components/empty-state"
import { useSoulseekStatus } from "@/components/soulseek-indicator"
import { Button } from "@/components/ui/button"
import { chatApi, chatKeys, type RoomSummary, useChatOverview } from "@/lib/chat"
import { cn } from "@/lib/utils"
import { errorText } from "@/lib/api"
import { Spinner } from "@/components/ui/spinner"

/** Chat rooms: the ones delune is in, and the busiest public ones to join. */
export function RoomsPage() {
  const params = useParams({ strict: false }) as { room?: string }
  const room = params.room

  return (
    <div className="-mx-page mb-2 flex min-h-0 flex-1 overflow-hidden sm:mx-0 md:mb-8 lg:rounded-3xl lg:border lg:bg-card/40">
      <aside className={cn("flex min-h-0 w-full flex-col lg:w-[300px] lg:shrink-0 lg:border-r", room && "hidden lg:flex")}>
        <RoomList active={room} />
      </aside>
      <section className={cn("min-h-0 flex-1", room ? "flex" : "hidden lg:flex")}>
        {room ? (
          <Room key={room} name={room} />
        ) : (
          <div className="flex flex-1 items-center justify-center" aria-hidden>
            <Users className="size-12 text-ornament" strokeWidth={1.4} />
          </div>
        )}
      </section>
    </div>
  )
}

function RoomList({ active }: { active?: string }) {
  const overview = useChatOverview()
  const navigate = useNavigate()
  const client = useQueryClient()
  const [filter, setFilter] = useState("")
  const refresh = useMutation({
    mutationFn: chatApi.refreshRooms,
    // The fresh list comes back as a chat event; ask now too, without a fixed wait.
    onSuccess: () => void client.invalidateQueries({ queryKey: chatKeys.overview }),
  })
  const rooms = overview.data?.rooms ?? []
  const needle = filter.trim().toLowerCase()
  const joined = rooms.filter((r) => r.joined)
  const available = rooms.filter((r) => !r.joined && (!needle || r.name.toLowerCase().includes(needle)))

  return (
    <>
      <form
        className="flex shrink-0 gap-2 border-b px-page py-3 sm:px-3"
        onSubmit={(e) => {
          e.preventDefault()
          const name = filter.trim()
          if (name) void navigate({ to: "/soulseek/rooms/$room", params: { room: name } })
        }}
      >
        <Input
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder="Find or create a room"
          aria-label="Room name"
          className={FIELD}
        />
        <Button type="button" variant="outline" size="icon-action" onClick={() => refresh.mutate()} aria-label="Refresh room list">
          <Spinner icon={RefreshCw} spinning={refresh.isPending} />
        </Button>
      </form>
      <div className="scrollbar-themed min-h-0 flex-1 overflow-y-auto p-2">
        {needle && !rooms.some((r) => r.name.toLowerCase() === needle) && (
          <Link
            to="/soulseek/rooms/$room"
            params={{ room: filter.trim() }}
            className="mb-2 flex items-center gap-3 rounded-xl px-3 py-3 type-body transition-colors hover:bg-accent/60"
          >
            <MessageSquarePlus className="size-5 text-primary" /> Open “{filter.trim()}”
          </Link>
        )}
        {joined.length > 0 && <RoomGroup title="Joined" rooms={joined} active={active} />}
        <RoomGroup title="Public rooms" rooms={available} active={active} />
        {overview.isPending ? (
          <SkeletonRows art="none" count={6} className="px-3" />
        ) : overview.isError && !overview.data ? (
          <SectionError error={overview.error} retry={() => void overview.refetch()} className="px-3" />
        ) : (
          rooms.length === 0 && <EmptyLine className="px-3">No rooms yet</EmptyLine>
        )}
      </div>
    </>
  )
}

function RoomGroup({ title, rooms, active }: { title: string; rooms: RoomSummary[]; active?: string }) {
  if (!rooms.length) return null
  return (
    <section className="mb-3">
      <h2 className="px-3 pt-2 pb-2 type-footnote text-muted-foreground">{title}</h2>
      <ul>
        {rooms.map((r) => (
          <li key={r.name}>
            <Link
              to="/soulseek/rooms/$room"
              params={{ room: r.name }}
              className={cn(
                "flex items-center gap-3 rounded-xl px-3 py-2 transition-colors hover:bg-accent/60",
                active === r.name && "bg-accent",
              )}
            >
              <span className={cn("min-w-0 flex-1 truncate type-body", r.unread > 0 && "font-semibold")}>{r.name}</span>
              {r.unread > 0 ? (
                <span className="rounded-full bg-primary px-2 type-caption leading-5 font-semibold text-primary-foreground">
                  {r.unread > 99 ? "99+" : r.unread}
                </span>
              ) : (
                <span className="type-footnote text-muted-foreground">{r.members.toLocaleString()}</span>
              )}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  )
}

function Room({ name }: { name: string }) {
  const client = useQueryClient()
  const status = useSoulseekStatus()
  const [showMembers, setShowMembers] = useState(false)
  const room = useQuery({ queryKey: chatKeys.room(name), queryFn: () => chatApi.room(name) })
  const refresh = () => {
    void client.invalidateQueries({ queryKey: chatKeys.overview })
    void client.invalidateQueries({ queryKey: chatKeys.room(name) })
  }
  useEffect(() => {
    if (room.dataUpdatedAt) void client.invalidateQueries({ queryKey: chatKeys.overview })
  }, [room.dataUpdatedAt, client])
  const join = useMutation({ meta: { quiet: true }, mutationFn: () => chatApi.join(name), onSuccess: refresh })
  const leave = useMutation({ mutationFn: () => chatApi.leave(name), onSuccess: refresh })
  const members = useMemo(
    () => [...(room.data?.members ?? [])].sort((a, b) => a.username.localeCompare(b.username, undefined, { sensitivity: "base" })),
    [room.data?.members],
  )
  const joined = room.data?.joined ?? false

  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex min-h-0 flex-1 flex-col">
        <header className="flex shrink-0 items-center gap-2 border-b px-3 py-3 sm:px-5">
          <Link to="/soulseek/rooms" className="rounded-lg p-2 text-muted-foreground hover:text-foreground lg:hidden" aria-label="All rooms">
            <ChevronLeft className="size-5" />
          </Link>
          <div className="min-w-0 flex-1">
            <p className="truncate type-headline">{name}</p>
            {joined && <p className="type-footnote text-muted-foreground">{members.length.toLocaleString()} here</p>}
          </div>
          {joined && (
            <>
              <Button variant="ghost" size="sm" onClick={() => setShowMembers((v) => !v)} className="xl:hidden" aria-pressed={showMembers}>
                <Users /> <span className="hidden sm:inline">People</span>
              </Button>
              <Button variant="ghost" size="sm" onClick={() => leave.mutate()} disabled={leave.isPending} className="text-muted-foreground">
                <LogOut /> <span className="hidden sm:inline">Leave</span>
              </Button>
            </>
          )}
        </header>
        {joined ? (
          <ChatThread
            messages={room.data?.messages ?? []}
            self={status.data?.username ?? null}
            placeholder={`Say something in ${name}`}
            disabled={status.data?.state !== "online"}
            empty={<>No messages yet</>}
            senders
            onSend={(text) => chatApi.say(name, text)}
          />
        ) : room.data ? (
          <EmptyState
            illumination={0.1}
            title={`Not in ${name} yet`}
            className="my-auto"
            action={
              <div className="flex flex-col items-center gap-3">
                <Button onClick={() => join.mutate()} disabled={join.isPending || status.data?.state !== "online"}>
                  {join.isPending && <Spinner />} Join
                </Button>
                {join.isError && <p className="type-footnote text-destructive">{errorText(join.error)}</p>}
              </div>
            }
          />
        ) : room.isError ? (
          <ErrorState error={room.error} retry={() => void room.refetch()} className="my-auto" />
        ) : null}
      </div>
      {joined && (
        <aside className={cn("scrollbar-themed min-h-0 w-60 shrink-0 overflow-y-auto border-l p-2", showMembers ? "block" : "hidden xl:block")}>
          <h2 className="px-2 pt-1 pb-2 type-footnote text-muted-foreground">People here</h2>
          <ul>
            {members.map((m) => (
              <li key={m.username}>
                <Link
                  to="/soulseek/users/$username"
                  params={{ username: m.username }}
                  className="flex items-center gap-2 rounded-lg px-2 py-2 type-body hover:bg-accent/60"
                >
                  <span
                    className={cn("size-2 shrink-0 rounded-full", m.presence === "online" ? "bg-q-lossless" : m.presence === "away" ? "bg-warning" : "bg-tertiary-foreground")}
                    aria-hidden
                  />
                  <span className="truncate">{m.username}</span>
                </Link>
              </li>
            ))}
          </ul>
        </aside>
      )}
    </div>
  )
}
