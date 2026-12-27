import { ListChecks, ListPlus, UserRoundCheck, UserRoundPlus } from "lucide-react"
import { useState } from "react"

import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import {
  followOf,
  useAlbumFollows,
  useFollow,
  useFollowAlbum,
  useFollows,
  useUnfollow,
  useUnfollowAlbum,
} from "@/lib/automation"
import { useMe } from "@/lib/session"
import { toast } from "@/lib/toast"
import { looseSame, titleKey } from "@/lib/track-name"
import { cn } from "@/lib/utils"

/**
 * Follow an artist, from anywhere they're named — or, given `album`, keep that album
 * complete.
 *
 * The two often sit side by side, so they read differently: a person for the artist
 * (their new releases go on the wishlist) and a checklist for the album (its missing
 * tracks, and any added later, do). Turning one on says what it does, since a phone
 * has no hover to explain it.
 */
export function FollowButton({
  artist,
  album,
  size = "default",
  iconOnly = false,
}: {
  artist: string
  album?: string | null
  /** `action`: beside a page's primary action (Album), the same square as its other icon buttons. */
  size?: "default" | "small" | "action"
  /** A round icon button, its words in the tooltip and for screen readers. */
  iconOnly?: boolean
}) {
  const me = useMe()
  const artistFollow = useArtistFollow(artist)
  const albumFollow = useAlbumFollow(artist, album ?? null)
  const { following, follow, unfollow } = album ? albumFollow : artistFollow
  const [justFollowed, setJustFollowed] = useState(false)
  const busy = follow.isPending

  if (!me.permissions.download || !me.permissions.search) return null

  const toggle = () => {
    if (busy) return
    if (following) {
      // No second tap to make sure: it goes at once, with Undo in the toast.
      unfollow.mutate(following)
      setJustFollowed(false)
      return
    }
    // Following again while Undo is up is the Undo, and says nothing more.
    if (follow.mutate()) return
    toast(album ? `Keeping ${album} complete` : `Following ${artist}`)
    setJustFollowed(true)
    window.setTimeout(() => setJustFollowed(false), 900)
  }

  // Optimistic (lib/automation.ts): the new state shows at once, so there's nothing to wait for.
  const Icon = album
      ? following
        ? ListChecks
        : ListPlus
      : following
        ? UserRoundCheck
        : UserRoundPlus
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            type="button"
            onClick={toggle}
            aria-busy={busy}
            aria-pressed={!!following}
            aria-label={iconOnly ? (album ? "Keep album complete" : "Follow artist") : undefined}
            className={cn(
              "group inline-flex shrink-0 items-center gap-2 rounded-full border font-medium outline-none transition-colors",
              "focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-70",
              iconOnly
                ? size === "action"
                  ? "size-12 justify-center rounded-xl"
                  : "size-10 justify-center"
                : size === "small"
                  ? "h-8 px-3 type-footnote"
                  : "h-9 px-4 type-detail",
              following
                ? "border-primary/40 bg-primary/15 text-primary hover:border-destructive/40 hover:bg-destructive/10 hover:text-destructive"
                : "border-border bg-card/60 text-foreground hover:border-primary/50 hover:bg-primary/10 hover:text-primary",
            )}
          />
        }
      >
        <Icon
          className={cn(
            size === "small" && !iconOnly ? "size-3.5" : size === "action" ? "size-5" : "size-4",
            // One nudge when it's switched on, rather than motion on every hover.
            justFollowed && "origin-center animate-[wiggle_0.7s_ease-in-out]",
          )}
          strokeWidth={1.9}
        />
        {iconOnly ? null : following ? (
          <>
            <span className="group-hover:hidden">{album ? "Keeping complete" : "Following artist"}</span>
            <span className="hidden group-hover:inline">{album ? "Stop keeping complete" : "Unfollow artist"}</span>
          </>
        ) : album ? (
          "Keep album complete"
        ) : (
          "Follow artist"
        )}
      </TooltipTrigger>
      <TooltipContent>
        {album
          ? following
            ? "Missing tracks from this album, and any added later, go on your wishlist"
            : "Just this album: get the tracks it's missing, and any added later"
          : following
            ? `New albums and EPs from ${artist} go on your wishlist`
            : `Everything new from ${artist}: their next albums and EPs go on your wishlist`}
      </TooltipContent>
    </Tooltip>
  )
}

export function useArtistFollow(artist: string) {
  const follows = useFollows()
  const follow = useFollow()
  const unfollow = useUnfollow()
  const found = followOf(follows.data, artist)
  return {
    following: found?.deezer_id,
    /** True when this took back an unfollow instead of following anew. */
    follow: {
      isPending: follow.isPending,
      mutate: () => unfollow.undo(`artist:${titleKey(artist)}`) || (follow.mutate(artist), false),
    },
    unfollow: {
      mutate: (id: number) => unfollow.remove(id, `artist:${titleKey(artist)}`, `Unfollowed ${artist}`),
    },
  }
}

export function useAlbumFollow(artist: string, album: string | null) {
  const follows = useAlbumFollows()
  const follow = useFollowAlbum()
  const unfollow = useUnfollowAlbum()
  const found = album
    ? (follows.data ?? []).find(
        (f) =>
          // The album by main's tolerant match ("Glass Hours" is "Glass Hours (Deluxe)"); the
          // artist exactly, so "Velvet" isn't "Velvet Harbor".
          looseSame(f.title, album) && !!titleKey(artist) && titleKey(f.artist) === titleKey(artist),
      )
    : undefined
  return {
    following: found?.id,
    follow: {
      isPending: follow.isPending,
      mutate: () =>
        !!album && (unfollow.undo(`album:${titleKey(artist)}/${titleKey(album)}`) || (follow.mutate({ artist, album }), false)),
    },
    unfollow: {
      mutate: (id: number) =>
        album && unfollow.remove(id, `album:${titleKey(artist)}/${titleKey(album)}`, `Stopped keeping ${album}`),
    },
  }
}
