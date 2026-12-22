import { useQueryClient } from "@tanstack/react-query"
import { type ErrorComponentProps, useRouter } from "@tanstack/react-router"
import { useEffect } from "react"

import { ErrorState } from "@/components/empty-state"
import { errorText } from "@/lib/api"

/**
 * A page that throws while drawing: the shell and nav stay, the page says so, and Try again
 * asks the server afresh and draws it again. Moving to another page clears it on its own.
 */
export function RouteError({ error, reset }: ErrorComponentProps) {
  const router = useRouter()
  const client = useQueryClient()
  useEffect(() => console.error(error), [error])
  const retry = async () => {
    await client.invalidateQueries({ type: "active" })
    reset()
    await router.invalidate()
  }
  // The button already says Try again, so a page that threw just says what happened.
  const line = errorText(error)
  const title = line.endsWith("Try again.") ? "This page didn't load" : line
  return <ErrorState message={title} retry={() => void retry()} className="py-24" />
}
