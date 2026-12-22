import { SendHorizontal } from "lucide-react"
import { useEffect, useLayoutEffect, useRef, useState } from "react"

import { type ChatMessage, chatTime } from "@/lib/chat"
import { cn } from "@/lib/utils"
import { errorText } from "@/lib/api"

type Props = {
  messages: ChatMessage[]
  /** Our Soulseek name, to tell our own lines apart in rooms. */
  self: string | null
  placeholder: string
  onSend: (text: string) => Promise<unknown>
  disabled?: boolean
  empty: React.ReactNode
  /** Rooms: a name over each run of someone else's lines. */
  senders?: boolean
}

const GROUP_GAP = 5 * 60
const TIME_GAP = 15 * 60

/**
 * A chat log and a composer, as bubbles like iOS: ours on the right, theirs on the left.
 * Lines from one person within a few minutes join up; a time sits between quiet stretches.
 * New lines keep the view at the bottom unless you've scrolled up to read.
 */
export function ChatThread({ messages, self, placeholder, onSend, disabled, empty, senders }: Props) {
  const log = useRef<HTMLDivElement>(null)
  const pinned = useRef(true)

  useLayoutEffect(() => {
    const el = log.current
    if (el && pinned.current) el.scrollTop = el.scrollHeight
  }, [messages.length])

  const mine = (m: ChatMessage) => m.outgoing || (!!self && m.from === self)

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div
        ref={log}
        onScroll={(e) => {
          const el = e.currentTarget
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
        }}
        className="scrollbar-themed min-h-0 flex-1 overflow-y-auto px-3 py-4 sm:px-6"
        aria-live="polite"
      >
        {messages.length === 0 ? (
          <div className="flex h-full items-center justify-center text-center type-body text-muted-foreground">{empty}</div>
        ) : (
          <ol>
            {messages.map((m, i) => {
              const previous = messages[i - 1]
              const own = mine(m)
              const timeAbove = !previous || m.at - previous.at >= TIME_GAP
              const starts = timeAbove || previous.from !== m.from || m.at - previous.at >= GROUP_GAP
              return (
                <li key={m.id} className={cn("flex flex-col", own ? "items-end" : "items-start", starts ? "pt-3" : "pt-0.5")}>
                  {timeAbove && (
                    <time className="w-full pt-2 pb-2 text-center type-footnote text-muted-foreground">{chatTime(m.at)}</time>
                  )}
                  {senders && !own && starts && (
                    <p className="px-3 pb-1 type-footnote font-medium text-muted-foreground">{m.from}</p>
                  )}
                  <p
                    title={chatTime(m.at)}
                    className={cn(
                      "max-w-[min(80%,34rem)] rounded-[20px] px-3.5 py-2 type-body leading-snug break-words whitespace-pre-wrap",
                      own ? "bg-primary text-primary-foreground" : "bg-accent text-foreground",
                    )}
                  >
                    {m.text}
                  </p>
                </li>
              )
            })}
          </ol>
        )}
      </div>
      <Composer placeholder={placeholder} onSend={onSend} disabled={disabled} />
    </div>
  )
}

function Composer({ placeholder, onSend, disabled }: { placeholder: string; onSend: (text: string) => Promise<unknown>; disabled?: boolean }) {
  const [text, setText] = useState("")
  const [sending, setSending] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const box = useRef<HTMLTextAreaElement>(null)

  // Grow with the text, up to a few lines.
  useEffect(() => {
    const el = box.current
    if (!el) return
    el.style.height = "auto"
    el.style.height = `${Math.min(el.scrollHeight, 160)}px`
  }, [text])

  const send = async () => {
    const value = text.trim()
    if (!value || sending) return
    setSending(true)
    setError(null)
    try {
      await onSend(value)
      setText("")
    } catch (e) {
      setError(errorText(e))
    } finally {
      setSending(false)
      box.current?.focus()
    }
  }

  return (
    <div className="border-t px-3 pt-3 pb-3 sm:px-5">
      {error && <p className="mb-2 type-footnote text-destructive">{error}</p>}
      <div className="flex items-end gap-2 rounded-2xl border border-input bg-card/70 p-1.5 pl-4 focus-within:border-primary/50">
        <textarea
          ref={box}
          value={text}
          rows={1}
          disabled={disabled}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault()
              void send()
            }
          }}
          placeholder={placeholder}
          className="max-h-40 min-h-9 flex-1 resize-none bg-transparent py-2 type-body outline-none placeholder:text-tertiary-foreground disabled:opacity-50"
        />
        <button
          type="button"
          onClick={() => void send()}
          disabled={disabled || sending || !text.trim()}
          aria-label="Send"
          className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-primary text-primary-foreground transition-opacity disabled:opacity-30"
        >
          <SendHorizontal className="size-[18px]" />
        </button>
      </div>
    </div>
  )
}
