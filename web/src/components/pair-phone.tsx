import { Dialog } from "@base-ui/react/dialog"
import { useMutation } from "@tanstack/react-query"
import { Check, Copy, RotateCw, X } from "lucide-react"
import { useEffect, useRef, useState } from "react"

import { Button } from "@/components/ui/button"
import { api, errorText } from "@/lib/api"
import { cn } from "@/lib/utils"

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
  const [server, setServer] = useState("")
  const [copied, setCopied] = useState(false)
  // Without an address, the server picks: its public address, or where this page is open.
  const pair = useMutation({
    meta: { quiet: true },
    mutationFn: api.pairCode,
    onSuccess: (made) => setServer(made.server),
  })
  const latest = useRef({ pair, server })
  latest.current = { pair, server }
  const left = useSecondsLeft(pair.data?.expires_at)
  const expired = !!pair.data && left === 0

  // A fresh code each time the sheet opens; codes work once and expire.
  useEffect(() => {
    const { pair, server } = latest.current
    if (open) pair.mutate(server || null)
    else pair.reset()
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
        <Dialog.Backdrop className="fixed inset-0 z-50 bg-scrim backdrop-blur-md transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <Dialog.Popup className="fixed inset-x-0 bottom-0 z-50 flex max-h-[92dvh] flex-col overflow-y-auto rounded-t-3xl border-t bg-card p-page outline-none transition-transform duration-200 data-ending-style:translate-y-full data-starting-style:translate-y-full sm:inset-0 sm:m-auto sm:h-fit sm:w-[min(94vw,420px)] sm:rounded-3xl sm:border sm:shadow-[0_40px_120px_-20px_rgb(0_0_0/0.8)] sm:data-ending-style:translate-y-0 sm:data-starting-style:translate-y-0">
          <div className="flex items-center gap-3">
            <Dialog.Title className="flex-1 type-title">Pair a phone</Dialog.Title>
            <Dialog.Close
              aria-label="Close"
              className="flex size-9 items-center justify-center rounded-full text-muted-foreground outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            >
              <X className="size-4" />
            </Dialog.Close>
          </div>

          <div
            className={cn(
              "relative mx-auto mt-group aspect-square w-full max-w-[280px] overflow-hidden rounded-2xl",
              // While the code is made, the square breathes where the QR will be (round 9).
              pair.data
                ? "bg-white"
                : pair.isError
                  ? "border border-dashed bg-muted/40"
                  : "animate-pulse bg-muted/70 motion-reduce:animate-none",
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
                onClick={() => pair.mutate(server || null)}
                className="absolute inset-0 flex items-center justify-center gap-2 type-body font-semibold text-black"
              >
                <RotateCw className="size-4" /> New code
              </button>
            )}
          </div>

          {pair.data && !expired && (
            <div className="mt-4 flex items-baseline justify-center gap-3">
              {/* The QR is what the phone reads; the code backs it up, a step under the title. */}
              <p className="font-mono type-section font-semibold tracking-[0.12em]">{pair.data.code}</p>
              <p className="type-detail text-muted-foreground tabular-nums">
                {Math.floor(left / 60)}:{String(left % 60).padStart(2, "0")}
              </p>
            </div>
          )}
          {pair.isError && <p className="mt-4 text-center type-detail text-destructive">{errorText(pair.error)}</p>}

          <form
            className="mt-group flex gap-2"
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
              className="h-11 min-w-0 flex-1 rounded-xl border bg-background px-3 type-row-title outline-none focus-visible:ring-2 focus-visible:ring-ring"
            />
            {server !== pair.data?.server && (
              <Button type="submit" variant="outline" disabled={!server || pair.isPending}>
                Use
              </Button>
            )}
            {pair.data && server === pair.data.server && (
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
