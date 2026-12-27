import { useWindowVirtualizer } from "@tanstack/react-virtual"
import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react"

import { ROW_HEIGHT, ResultRow } from "@/components/results/result-row"
import type { Candidate } from "@/lib/api"

const desktopQuery = "(min-width: 768px)"
function useIsDesktop() {
  return useSyncExternalStore(
    (notify) => {
      const media = window.matchMedia(desktopQuery)
      media.addEventListener("change", notify)
      return () => media.removeEventListener("change", notify)
    },
    () => window.matchMedia(desktopQuery).matches,
  )
}

/** Where the selected folder is now; the top row when it's gone or nothing is selected yet. */
export function selectedIndex(candidates: readonly Candidate[], id: string | null) {
  return Math.max(0, id === null ? 0 : candidates.findIndex((c) => c.id === id))
}

type Props = {
  candidates: Candidate[]
  /** The selected folder's id, so the selection stays on it while the list re-sorts. */
  selected: string | null
  onSelect: (id: string) => void
  onOpen: (candidate: Candidate) => void
  /** The copy itself, from a row whose tap opens the library's album. */
  onOpenCopy: (candidate: Candidate) => void
  /** Rows highlight the selection only once someone starts using the keyboard. */
  keyboard: boolean
  onKeyboard: (active: boolean) => void
  onLeaveTop: () => void
  /** Pause keyboard handling, e.g. while a modal is open. */
  paused: boolean
}

/** A virtualised list: 800 results scroll as smoothly as 8. */
export function ResultList({ candidates, selected: selectedId, onSelect, onOpen, onOpenCopy, keyboard, onKeyboard, onLeaveTop, paused }: Props) {
  const selected = selectedIndex(candidates, selectedId)
  const listRef = useRef<HTMLDivElement>(null)
  const rowHeight = useIsDesktop() ? ROW_HEIGHT.desktop : ROW_HEIGHT.mobile
  const [scrollMargin, setScrollMargin] = useState(0)

  useLayoutEffect(() => {
    const measure = () => {
      const el = listRef.current
      if (el) setScrollMargin(el.getBoundingClientRect().top + window.scrollY)
    }
    measure()
    window.addEventListener("resize", measure)
    return () => window.removeEventListener("resize", measure)
  }, [])

  const virtualizer = useWindowVirtualizer({
    count: candidates.length,
    estimateSize: () => rowHeight,
    overscan: 6,
    scrollMargin,
  })

  // Rows change height between phone and desktop layouts; re-measure when they do.
  useEffect(() => virtualizer.measure(), [rowHeight, virtualizer])

  useEffect(() => {
    if (paused) return
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLElement && e.target.closest("input, textarea, [role=dialog]")) return
      const move = (index: number) => {
        const to = candidates[index]
        if (!to) return
        onSelect(to.id)
        virtualizer.scrollToIndex(index, { align: "auto" })
      }
      if (e.key === "ArrowDown" || e.key === "j") {
        e.preventDefault()
        if (!keyboard) {
          onKeyboard(true)
          return move(Math.min(selected, candidates.length - 1))
        }
        move(Math.min(selected + 1, candidates.length - 1))
      } else if (e.key === "ArrowUp" || e.key === "k") {
        e.preventDefault()
        if (!keyboard) return onKeyboard(true)
        if (selected === 0) return onLeaveTop()
        move(selected - 1)
      } else if (e.key === "Enter" && keyboard && candidates[selected]) {
        e.preventDefault()
        onOpen(candidates[selected])
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [paused, keyboard, selected, candidates, onSelect, onOpen, onKeyboard, onLeaveTop, virtualizer])

  return (
    <div ref={listRef} role="list" aria-label="Search results" className="relative" style={{ height: virtualizer.getTotalSize() }}>
      {virtualizer.getVirtualItems().map((item) => {
        const candidate = candidates[item.index]
        return (
          <div
            key={candidate.id}
            role="listitem"
            className="absolute inset-x-0 top-0 py-0.5"
            style={{ height: rowHeight, transform: `translateY(${item.start - scrollMargin}px)` }}
          >
            <ResultRow
              candidate={candidate}
              selected={keyboard && item.index === selected}
              onOpen={() => onOpen(candidate)}
              onOpenCopy={() => onOpenCopy(candidate)}
              onHover={() => keyboard && item.index !== selected && onSelect(candidate.id)}
            />
          </div>
        )
      })}
    </div>
  )
}

export function ResultHeader() {
  return (
    <div className="hidden grid-cols-[52px_112px_minmax(0,1fr)_84px_80px_84px_118px] gap-x-4 pr-5 pb-2 pl-3 type-footnote text-tertiary-foreground md:grid">
      <span />
      <span>Quality</span>
      <span>Release</span>
      <span>Tracks</span>
      <span>Length</span>
      <span>Size</span>
      <span>Availability</span>
    </div>
  )
}
