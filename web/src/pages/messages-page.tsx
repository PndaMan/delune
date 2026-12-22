import { useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { ChevronLeft, MessagesSquare, PenSquare, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"

import { SkeletonRows } from "@/components/ui/skeleton"
import { FIELD, Input } from "@/components/ui/input"
import { ChatThread } from "@/components/chat-thread"
import { EmptyLine, ErrorState, SectionError } from "@/components/empty-state"
import { Avatar } from "@/components/profile-menu"
import { useSoulseekStatus } from "@/components/soulseek-indicator"
import { Button } from "@/components/ui/button"
import { type ChatMessage, type ChatOverview, chatApi, chatKeys, chatTime, useChatOverview } from "@/lib/chat"
import { useUndoableRemoval } from "@/lib/removal"
import { cn } from "@/lib/utils"

/** Private conversations on delune's Soulseek account. */
export function MessagesPage() {
  const params = useParams({ strict: false }) as { username?: string }
  const username = params.username

  return (
    <div className="-mx-page mb-2 flex min-h-0 flex-1 overflow-hidden sm:mx-0 md:mb-8 lg:rounded-3xl lg:border lg:bg-card/40">
      <aside className={cn("flex min-h-0 w-full flex-col lg:w-[320px] lg:shrink-0 lg:border-r", username && "hidden lg:flex")}>
        <Conversations active={username} />
      </aside>
      <section className={cn("min-h-0 flex-1 flex-col", username ? "flex" : "hidden lg:flex")}>
        {username ? (
          <Conversation key={username} username={username} />
        ) : (
          <div className="flex flex-1 items-center justify-center" aria-hidden>
            <MessagesSquare className="size-12 text-ornament" strokeWidth={1.4} />
          </div>
        )}
      </section>
    </div>
  )
}

function Conversations({ active }: { active?: string }) {
  const overview = useChatOverview()
  const navigate = useNavigate()
  const [name, setName] = useState("")

  return (
    <>
      <form
        className="flex shrink-0 gap-2 border-b px-page py-3 sm:px-3"
        onSubmit={(e) => {
          e.preventDefault()
          if (name.trim()) void navigate({ to: "/soulseek/messages/$username", params: { username: name.trim() } })
          setName("")
        }}
      >
        <Input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Message someone"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          aria-label="Soulseek username to message"
          className={FIELD}
        />
        <Button type="submit" variant="outline" size="icon-action" disabled={!name.trim()} aria-label="Start conversation">
          <PenSquare />
        </Button>
      </form>
      <ul className="scrollbar-themed min-h-0 flex-1 overflow-y-auto p-2">
        {overview.isPending ? (
          <li>
            <SkeletonRows art="avatar" count={5} className="px-3" />
          </li>
        ) : overview.isError && !overview.data ? (
          <li>
            <SectionError error={overview.error} retry={() => void overview.refetch()} className="px-3" />
          </li>
        ) : (
          overview.data?.conversations.length === 0 && (
            <li>
              <EmptyLine className="px-3">No messages yet</EmptyLine>
            </li>
          )
        )}
        {overview.data?.conversations.map((c) => (
          <li key={c.username}>
            <Link
              to="/soulseek/messages/$username"
              params={{ username: c.username }}
              className={cn(
                "flex items-center gap-3 rounded-xl px-3 py-3 transition-colors hover:bg-accent/60",
                active === c.username && "bg-accent",
              )}
            >
              <Avatar name={c.username} />
              <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                  <span className={cn("truncate type-body", c.unread > 0 && "font-semibold")}>{c.username}</span>
                  {c.last && <span className="ml-auto shrink-0 type-footnote text-muted-foreground">{chatTime(c.last.at)}</span>}
                </span>
                <span className={cn("block truncate type-body", c.unread > 0 ? "text-foreground" : "text-muted-foreground")}>
                  {c.last ? `${c.last.outgoing ? "You: " : ""}${c.last.text}` : "No messages yet"}
                </span>
              </span>
              {c.unread > 0 && <span className="size-2.5 shrink-0 rounded-full bg-primary" aria-label={`${c.unread} unread`} />}
            </Link>
          </li>
        ))}
      </ul>
    </>
  )
}

function Conversation({ username }: { username: string }) {
  const client = useQueryClient()
  const navigate = useNavigate()
  const status = useSoulseekStatus()
  const messages = useQuery({
    queryKey: chatKeys.conversation(username),
    queryFn: () => chatApi.conversation(username),
  })
  // Opening a conversation marks it read on the server; refresh the unread counts.
  useEffect(() => {
    if (messages.dataUpdatedAt) void client.invalidateQueries({ queryKey: chatKeys.overview })
  }, [messages.dataUpdatedAt, client])
  // Mail's delete: back to the list with the conversation gone, Undo for six seconds, and the
  // server forgets it when the toast goes.
  const forget = useUndoableRemoval(
    {
      queryKey: chatKeys.overview,
      remove: (who: string) => chatApi.forget(who),
      drop: (data: ChatOverview, who: string) => ({
        ...data,
        conversations: data.conversations.filter((c) => c.username !== who),
      }),
    },
    "Conversation deleted",
  )
  const deleteIt = () => {
    void navigate({ to: "/soulseek/messages" })
    forget(username)
  }

  return (
    <>
      <header className="flex shrink-0 items-center gap-3 border-b px-3 py-3 sm:px-5">
        <Link to="/soulseek/messages" className="rounded-lg p-2 text-muted-foreground hover:text-foreground lg:hidden" aria-label="All conversations">
          <ChevronLeft className="size-5" />
        </Link>
        <Link
          to="/soulseek/users/$username"
          params={{ username }}
          className="flex min-w-0 flex-1 items-center gap-3 rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring"
          aria-label={`${username}, shares`}
        >
          <Avatar name={username} />
          <span className="min-w-0 truncate type-headline">{username}</span>
        </Link>
        <Button variant="ghost" size="sm" onClick={deleteIt} aria-label="Delete conversation" className="text-muted-foreground">
          <Trash2 />
        </Button>
      </header>
      {messages.isError ? (
        <ErrorState error={messages.error} retry={() => void messages.refetch()} className="my-auto" />
      ) : (
      <ChatThread
        messages={messages.data ?? []}
        self={status.data?.username ?? null}
        placeholder={`Message ${username}`}
        disabled={status.data?.state !== "online"}
        empty={messages.isPending ? null : <>Say hello to {username}.</>}
        onSend={async (text) => {
          // The server answers with the line itself: show it now, no refetch to wait on.
          const sent = await chatApi.send(username, text)
          client.setQueryData<ChatMessage[]>(chatKeys.conversation(username), (list = []) =>
            list.some((m) => m.id === sent.id) ? list : [...list, sent],
          )
        }}
      />
      )}
    </>
  )
}
