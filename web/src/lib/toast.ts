import { useSyncExternalStore } from "react"

/**
 * Short messages at the bottom of the screen (docs/ui-rounds/round-9/feedback.md):
 * - failures, always, with the reason (`toast(errorText(e), "error")`);
 * - significant async results only (a hunt landed, an import finished), never "Saved!";
 * - reversible actions, with Undo (`undoable`), instead of asking first.
 * One action per toast, three at most on screen.
 */

/** A button on the toast, e.g. "Open" to go to what was just made. */
export type ToastAction = { label: string; run: () => void }

export type Toast = {
  id: number
  message: string
  tone: "error" | "info"
  action?: ToastAction
  /** An undoable action: Undo puts it back, anything else lets it happen. */
  undo?: boolean
}

/** How long a toast stays: long enough to read, and to reach Undo (Material: 4–10 s). */
export const TOAST_MS = { info: 3500, action: 6000 } as const

let toasts: Toast[] = []
let next = 1
const listeners = new Set<() => void>()
const emit = () => listeners.forEach((listener) => listener())
/** What runs when a toast goes without Undo: the undoable action's commit. */
const closers = new Map<number, () => void>()

function push(toast: Omit<Toast, "id">, ms: number, onClose?: () => void): number {
  const id = next++
  const dropped = toasts.slice(0, -2)
  toasts = [...toasts.slice(-2), { ...toast, id }]
  if (onClose) closers.set(id, onClose)
  // A fourth toast pushes the oldest out; an undoable one that leaves early happens now.
  for (const old of dropped) close(old.id)
  emit()
  setTimeout(() => dismiss(id), ms)
  return id
}

function close(id: number) {
  const closer = closers.get(id)
  closers.delete(id)
  closer?.()
}

/** Show a short message at the bottom of the screen for a few seconds. */
export function toast(message: string, tone: Toast["tone"] = "info", action?: ToastAction) {
  // The same failure twice in a row is one message, not a stack.
  if (toasts.some((t) => t.message === message && !t.undo)) return
  push({ message, tone, action }, tone === "error" || action ? TOAST_MS.action : TOAST_MS.info)
}

/** Takes a toast away. An undoable one that wasn't undone happens now. */
export function dismiss(id: number) {
  if (!toasts.some((t) => t.id === id)) return
  toasts = toasts.filter((t) => t.id !== id)
  emit()
  close(id)
}

export type Undoable = {
  /** What happened, in two or three words: "Removed", "Notifications cleared". */
  message: string
  /** Shows it done, at once. */
  apply: () => void
  /** Puts it back as it was. */
  revert: () => void
  /** Tells the server, once the toast has gone without Undo. A failure reverts and says why. */
  commit: () => Promise<unknown>
  /** The line for a failed commit; defaults to the error's own. */
  onError?: (error: unknown) => void
}

const pending = new Set<() => void>()

/**
 * Mail's delete: the thing goes at once and a toast offers Undo for six seconds. The server
 * hears about it only when the toast goes (or the page is closed), so Undo never needs a second
 * call. Use it for anything a person would expect to take back: removing, dismissing, clearing,
 * cancelling. Keep the confirmation for data loss nobody expects.
 */
export function undoable({ message, apply, revert, commit, onError }: Undoable) {
  apply()
  let settled = false
  const run = () => {
    if (settled) return
    settled = true
    pending.delete(run)
    commit().catch((error: unknown) => {
      revert()
      onError?.(error)
    })
  }
  pending.add(run)
  const id = push({ message, tone: "info", undo: true }, TOAST_MS.action, run)
  // Undo: the toast's action. Taking it skips the commit.
  toasts = toasts.map((t) =>
    t.id === id
      ? {
          ...t,
          action: {
            label: "Undo",
            run: () => {
              settled = true
              pending.delete(run)
              closers.delete(id)
              revert()
            },
          },
        }
      : t,
  )
  emit()
}

/** Leaving the page sends whatever is still waiting on Undo. */
export function flushUndoables() {
  for (const run of [...pending]) run()
}

if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
  window.addEventListener("pagehide", flushUndoables)
}

/** The toasts on screen now (tests, and code outside React). */
export const currentToasts = () => toasts

export function useToasts() {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => toasts,
  )
}
