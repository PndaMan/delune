import { useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { ChevronLeft, MessagesSquare, PenSquare, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"

import { ChatThread } from "@/components/chat-thread"
import { ConfirmStrip } from "@/components/confirm-strip"
import { ErrorState } from "@/components/empty-state"
import { Avatar } from "@/components/profile-menu"
import { useSoulseekStatus } from "@/components/soulseek-indicator"
import { Button } from "@/components/ui/button"
import { type ChatMessage, type ChatOverview, chatApi, chatKeys, chatTime, useChatOverview } from "@/lib/chat"
import { useRemoval } from "@/lib/removal"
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
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Message someone"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          aria-label="Soulseek username to message"
          className="h-10 pointer-coarse:h-11 min-w-0 flex-1 rounded-xl border bg-background/50 px-3 type-body outline-none focus:border-primary/50"
        />
        <Button type="submit" variant="outline" className="h-10 rounded-xl" disabled={!name.trim()} aria-label="Start conversation">
          <PenSquare />
        </Button>
      </form>
      <ul className="scrollbar-themed min-h-0 flex-1 overflow-y-auto p-2">
        {overview.data?.conversations.length === 0 && (
          <li className="px-3 py-8 text-center type-body text-muted-foreground">No messages yet</li>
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
  const forget = useRemoval({
    queryKey: chatKeys.overview,
    remove: (who: string) => chatApi.forget(who),
    drop: (data: ChatOverview, who: string) => ({
      ...data,
      conversations: data.conversations.filter((c) => c.username !== who),
    }),
  })
  const [confirming, setConfirming] = useState(false)
  // Back to the list first, so the conversation never shows empty while it goes.
  const deleteIt = () => {
    setConfirming(false)
    void navigate({ to: "/soulseek/messages" })
    forget.mutate(username)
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
        <Button variant="ghost" size="sm" onClick={() => setConfirming(true)} aria-label="Delete conversation" className="text-muted-foreground">
          <Trash2 />
        </Button>
      </header>
      {confirming && (
        <ConfirmStrip
          className="shrink-0 border-b"
          question="Delete this conversation?"
          onCancel={() => setConfirming(false)}
          onConfirm={deleteIt}
        />
      )}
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
