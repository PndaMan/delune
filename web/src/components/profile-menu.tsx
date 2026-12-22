import { useNavigate } from "@tanstack/react-router"
import { BookOpen, History, ListMusic, LogOut, SlidersHorizontal, Smartphone } from "lucide-react"
import { useState } from "react"

import { Moon } from "@/components/moon"
import { PairPhoneSheet } from "@/components/pair-phone"
import { describeSoulseek, useSoulseekStatus } from "@/components/soulseek-indicator"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { avatarUrl } from "@/lib/appearance"
import { ROLE_LABELS } from "@/lib/roles"
import { initial, useMe, useSignOut } from "@/lib/session"
import { cn } from "@/lib/utils"

const TONE_DOT = { good: "bg-q-lossless", wait: "bg-q-hires", bad: "bg-destructive" } as const

/** The signed-in person at the foot of the rail, with Soulseek's status on their avatar. */
export function ProfileMenu({ side = "right" }: { side?: "right" | "bottom" }) {
  const me = useMe()
  const navigate = useNavigate()
  const signOut = useSignOut()
  const status = useSoulseekStatus()
  const soulseek = describeSoulseek(status.data, status.isError)
  const [pairing, setPairing] = useState(false)

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger
          aria-label={`${me.username}. ${soulseek.text}`}
          className="relative flex size-11 items-center justify-center rounded-full outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <Avatar name={me.username} src={avatarUrl(me.username, me.avatar)} className="size-9" />
          <span
            className={cn(
              "absolute right-0.5 bottom-0.5 size-3 rounded-full ring-[3px] ring-background",
              TONE_DOT[soulseek.tone],
            )}
            aria-hidden
          />
        </DropdownMenuTrigger>
        <DropdownMenuContent
          side={side}
          align="end"
          sideOffset={12}
          className="w-72 p-2 [&_[role=menuitem]]:gap-3 [&_[role=menuitem]]:px-3 [&_[role=menuitem]]:py-2 [&_[role=menuitem]]:type-detail"
        >
          <DropdownMenuItem
            onClick={() => void navigate({ to: "/settings/$section", params: { section: "account" } })}
            className="pt-2 pb-3"
          >
            <Avatar name={me.username} src={avatarUrl(me.username, me.avatar)} />
            <div className="min-w-0">
              <p className="truncate type-body font-semibold">{me.username}</p>
              <p className="type-footnote text-muted-foreground">
                {me.mode === "open" ? "Open mode, no sign-in" : ROLE_LABELS[me.role]}
              </p>
            </div>
          </DropdownMenuItem>
          <p className="flex items-center gap-3 border-t px-3 py-3 type-footnote text-muted-foreground">
            <Moon
              illumination={soulseek.illumination}
              size={16}
              className={cn(soulseek.tone === "wait" && "animate-pulse")}
            />
            <span className={cn("min-w-0", soulseek.tone === "bad" && "text-destructive")}>{soulseek.text}</span>
          </p>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => void navigate({ to: "/playlists" })}>
            <ListMusic /> Playlists
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void navigate({ to: "/diary" })}>
            <BookOpen /> Diary
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void navigate({ to: "/history" })}>
            <History /> History
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void navigate({ to: "/settings" })}>
            <SlidersHorizontal /> Settings
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => setPairing(true)}>
            <Smartphone /> Pair a phone
          </DropdownMenuItem>
          {me.mode === "navidrome" && (
            <DropdownMenuItem onClick={() => signOut.mutate()}>
              <LogOut /> Sign out
            </DropdownMenuItem>
          )}
        </DropdownMenuContent>
      </DropdownMenu>
      <PairPhoneSheet open={pairing} onClose={() => setPairing(false)} />
    </>
  )
}

/**
 * The one picture of a person (round 11): their photo, or their initial on the neutral wash (avatars
 * are ink, not the accent: round 7). Round everywhere; 40 in a row, bigger on their own page.
 */
export function Avatar({ name, src, className }: { name: string; src?: string | null; className?: string }) {
  if (src) {
    return <img src={src} alt="" className={cn("size-10 shrink-0 rounded-full object-cover", className)} />
  }
  return (
    <span
      className={cn(
        "flex size-10 shrink-0 items-center justify-center rounded-full bg-secondary type-body font-semibold text-muted-foreground",
        className,
      )}
      aria-hidden
    >
      {initial(name)}
    </span>
  )
}
