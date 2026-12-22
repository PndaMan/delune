import { type Dispatch, type SetStateAction, useEffect, useState } from "react"

// A page's own choices (filters, sort, which list) that should still be there when
// you come back to it, as on iOS where the page never went away. Kept for one
// scope at a time (the current search, say) and only while the tab is open.

let scope = ""
const values = new Map<string, unknown>()

export function useRemembered<T>(within: string, name: string, initial: T): [T, Dispatch<SetStateAction<T>>] {
  const [value, setValue] = useState<T>(() => (within === scope && values.has(name) ? (values.get(name) as T) : initial))
  useEffect(() => {
    if (within !== scope) {
      scope = within
      values.clear()
    }
    values.set(name, value)
  }, [within, name, value])
  return [value, setValue]
}

/** Only for tests. */
export function forgetRemembered() {
  scope = ""
  values.clear()
}
