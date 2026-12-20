import { useMutation, useQueryClient } from "@tanstack/react-query"

import { type SharingSettings, type SharingStatus, sharingApi } from "@/lib/sharing"

/** The server's range for upload slots. */
export const SLOTS_MIN = 1
export const SLOTS_MAX = 20

export const clampSlots = (n: number) => Math.min(SLOTS_MAX, Math.max(SLOTS_MIN, Math.round(n)))

/** Everyone in `banned` except `username`, matched without case, as the server does. */
export function withoutBlocked(banned: string[], username: string): string[] {
  const name = username.toLowerCase()
  return banned.filter((b) => b.toLowerCase() !== name)
}

/**
 * Sharing controls are for people who manage settings: the server refuses `/sharing` to
 * everyone else, so nobody else sees them (deny by default, even for admins of nothing).
 */
export function canControlSharing(permissions: { settings?: boolean } | undefined): boolean {
  return permissions?.settings === true
}

/**
 * Changes a few sharing settings and sends the rest back as they are. Shows the change at
 * once and puts it back if the server says no.
 */
export function useSharingChange() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: async (change: Partial<SharingSettings>) => {
      const current = client.getQueryData<SharingStatus>(["sharing"])
      if (!current) throw new Error("Sharing isn't loaded yet.")
      return sharingApi.update({ ...current.settings, ...change })
    },
    onMutate: async (change) => {
      await client.cancelQueries({ queryKey: ["sharing"] })
      const before = client.getQueryData<SharingStatus>(["sharing"])
      if (before) client.setQueryData<SharingStatus>(["sharing"], { ...before, settings: { ...before.settings, ...change } })
      return { before }
    },
    onError: (_error, _change, context) => {
      if (context?.before) client.setQueryData(["sharing"], context.before)
    },
    onSuccess: (status) => client.setQueryData(["sharing"], status),
  })
}
