import { Minus, Plus } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { errorText } from "@/lib/api"
import { useSharingStatus } from "@/lib/sharing"
import { canControlSharing, clampSlots, SLOTS_MAX, SLOTS_MIN, useSharingChange, withoutBlocked } from "@/lib/sharing-live"
import { initial, useMe } from "@/lib/session"

/** The top of Soulseek: sharing on or off and upload slots, applied as they change. */
export function SharingBar() {
  const me = useMe()
  if (!canControlSharing(me.permissions)) return null
  return <SharingControls />
}

function SharingControls() {
  const sharing = useSharingStatus()
  const change = useSharingChange()
  const s = sharing.data
  if (!s) return null
  const slots = s.settings.slots
  const setSlots = (n: number) => change.mutate({ slots: clampSlots(n) })

  return (
    <div className="mb-section max-w-xl">
      <label className="flex min-h-12 items-center justify-between gap-4 border-b py-1">
        <span className="type-body">Sharing</span>
        <Switch
          checked={s.settings.enabled}
          disabled={!s.library_dir}
          onCheckedChange={(enabled) => change.mutate({ enabled })}
        />
      </label>
      <div className="flex min-h-12 items-center justify-between gap-4 border-b py-1">
        <span className="type-body" id="upload-slots">
          Upload slots
        </span>
        <div className="flex items-center gap-1" role="group" aria-labelledby="upload-slots">
          <Button
            variant="ghost"
            size="icon"
            aria-label="Fewer upload slots"
            disabled={!s.settings.enabled || slots <= SLOTS_MIN}
            onClick={() => setSlots(slots - 1)}
          >
            <Minus />
          </Button>
          <span className="w-8 text-center type-body tabular-nums" aria-live="polite">
            {slots}
          </span>
          <Button
            variant="ghost"
            size="icon"
            aria-label="More upload slots"
            disabled={!s.settings.enabled || slots >= SLOTS_MAX}
            onClick={() => setSlots(slots + 1)}
          >
            <Plus />
          </Button>
        </div>
      </div>
      {change.error && <p className="mt-2 type-footnote text-destructive">{errorText(change.error)}</p>}
    </div>
  )
}

/** People blocked from downloading from us, each with a button to let them back in. */
export function BlockedList() {
  const me = useMe()
  if (!canControlSharing(me.permissions)) return null
  return <Blocked />
}

function Blocked() {
  const sharing = useSharingStatus()
  const change = useSharingChange()
  const banned = sharing.data?.settings.banned ?? []
  if (!banned.length) return null
  const sorted = [...banned].sort((a, b) => a.localeCompare(b, undefined, { sensitivity: "base" }))
  return (
    <section className="mt-section max-w-xl">
      <h2 className="type-section">Blocked</h2>
      <ul className="mt-1">
        {sorted.map((username) => (
          <li key={username} className="flex items-center gap-3 border-b py-3 last:border-b-0">
            <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-muted font-semibold text-muted-foreground">
              {initial(username)}
            </span>
            <span className="min-w-0 flex-1 truncate type-body">{username}</span>
            <Button
              variant="outline"
              size="sm"
              disabled={change.isPending}
              onClick={() => change.mutate({ banned: withoutBlocked(banned, username) })}
            >
              Unblock
            </Button>
          </li>
        ))}
      </ul>
    </section>
  )
}
