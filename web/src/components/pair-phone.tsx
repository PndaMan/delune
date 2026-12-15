import { Dialog } from "@base-ui/react/dialog"
import { useMutation } from "@tanstack/react-query"
import { Check, Copy, RotateCw, X } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { api } from "@/lib/api"
import { cn } from "@/lib/utils"

/** Where this page was opened, unless that's an address only this machine can use. */
function defaultServer(): string {
  const { origin, hostname } = window.location
  const local = hostname === "localhost" || hostname === "::1" || hostname.startsWith("127.")
  return local ? "" : origin
}

function useSecondsLeft(expiresAt: number | undefined) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!expiresAt) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [expiresAt])
  return expiresAt ? Math.max(0, Math.round(expiresAt - now / 1000)) : 0
}

/** A QR code the delune iPhone app scans (or the Camera app opens) to sign in as you. */
export function PairPhoneSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [server, setServer] = useState(defaultServer)
  const [copied, setCopied] = useState(false)
  const pair = useMutation({ meta: { quiet: true }, mutationFn: api.pairCode })
  const left = useSecondsLeft(pair.data?.expires_at)
  const expired = !!pair.data && left === 0

  // A fresh code each time the sheet opens; codes work once and expire.
  useEffect(() => {
    if (open && server) pair.mutate(server)
    if (!open) pair.reset()
  }, [open])

  const copy = async () => {
    if (!pair.data) return
    await navigator.clipboard.writeText(pair.data.link)
    setCopied(true)
    window.setTimeout(() => setCopied(false), 1500)
  }

  return (
    <Dialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-[#05060f]/70 backdrop-blur-md transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <Dialog.Popup className="fixed inset-x-0 bottom-0 z-50 flex max-h-[92dvh] flex-col overflow-y-auto rounded-t-3xl border-t bg-card p-6 outline-none transition-transform duration-200 data-ending-style:translate-y-full data-starting-style:translate-y-full sm:inset-0 sm:m-auto sm:h-fit sm:w-[min(94vw,420px)] sm:rounded-3xl sm:border sm:shadow-[0_40px_120px_-20px_rgb(0_0_0/0.8)] sm:data-ending-style:translate-y-0 sm:data-starting-style:translate-y-0">
          <div className="flex items-center gap-3">
            <Dialog.Title className="type-title flex-1 text-[22px]">Pair a phone</Dialog.Title>
            <Dialog.Close
              aria-label="Close"
              className="flex size-9 items-center justify-center rounded-full text-muted-foreground outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            >
              <X className="size-4" />
            </Dialog.Close>
          </div>

          <div
            className={cn(
              "relative mx-auto mt-6 aspect-square w-full max-w-[280px] overflow-hidden rounded-2xl",
              pair.data ? "bg-white" : "border border-dashed bg-muted/40",
            )}
          >
            {pair.data && (
              <img
                src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(pair.data.qr_svg)}`}
                alt={`Pairing code ${pair.data.code}`}
                className={expired ? "size-full opacity-10 blur-sm transition" : "size-full transition"}
              />
            )}
            {expired && (
              <button
                type="button"
                onClick={() => pair.mutate(server)}
                className="absolute inset-0 flex items-center justify-center gap-2 text-[15px] font-semibold text-[#0b0c10]"
              >
                <RotateCw className="size-4" /> New code
              </button>
            )}
          </div>

          {pair.data && !expired && (
            <div className="mt-5 flex items-baseline justify-center gap-3">
              <p className="font-mono text-[26px] font-semibold tracking-[0.12em]">{pair.data.code}</p>
              <p className="text-[14px] text-muted-foreground tabular-nums">
                {Math.floor(left / 60)}:{String(left % 60).padStart(2, "0")}
              </p>
            </div>
          )}
          {pair.isError && <p className="mt-4 text-center text-sm text-destructive">{pair.error.message}</p>}

          <form
            className="mt-6 flex gap-2"
            onSubmit={(event) => {
              event.preventDefault()
              pair.mutate(server)
            }}
          >
            <input
              value={server}
              onChange={(event) => setServer(event.target.value)}
              placeholder="https://music.example.com"
              aria-label="Address your phone reaches delune at"
              inputMode="url"
              className="h-10 min-w-0 flex-1 rounded-xl border bg-background px-3 text-[14px] outline-none focus-visible:ring-2 focus-visible:ring-ring"
            />
            {server !== pair.variables && (
              <Button type="submit" variant="outline" disabled={!server || pair.isPending}>
                Use
              </Button>
            )}
            {pair.data && server === pair.variables && (
              <Button type="button" variant="ghost" size="icon" aria-label="Copy link" onClick={() => void copy()}>
                {copied ? <Check /> : <Copy />}
              </Button>
            )}
          </form>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
