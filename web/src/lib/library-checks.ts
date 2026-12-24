import type { CheckProgress } from "@/lib/api.generated"

/** What every library check answers with besides its findings. */
export type BackgroundCheck = {
  checking: boolean
  checked_at: number | null
  /** Missing from servers older than this web app's own; never, in practice. */
  error?: string | null
  progress?: CheckProgress | null
}

/**
 * What a check's panel shows. Only a request still on its way shows as loading: a first check
 * that's running says how far it has got, and one that failed says why, with Try again.
 */
export type CheckPhase =
  | { kind: "checking"; progress: CheckProgress | null }
  | { kind: "failed"; reason: string }
  /** Results, with why the newest check failed when it did (these are from the one before). */
  | { kind: "ready"; failed: string | null }

export function checkPhase(data: BackgroundCheck): CheckPhase {
  if (data.checked_at === null) {
    if (data.checking) return { kind: "checking", progress: data.progress ?? null }
    if (data.error) return { kind: "failed", reason: data.error }
  }
  return { kind: "ready", failed: data.error ?? null }
}

/** "1,200 of 5,000". */
export const progressText = (progress: CheckProgress) =>
  `${progress.done.toLocaleString()} of ${progress.total.toLocaleString()}`

/** "312 of 1,500 checked", for a list that's still filling; null once it's whole. */
export const checkedText = (progress: CheckProgress | null | undefined) =>
  progress ? `${progressText(progress)} checked` : null

/**
 * While the server checks, ask again now and then: `library` over the events stream says when
 * it's done, and this covers a stream that dropped.
 */
export const pollWhileChecking = (query: { state: { data?: BackgroundCheck } }) =>
  query.state.data?.checking ? 2_000 : false

/** The album page's params for a row about one album. The page goes by artist and title, so an
 * album in the library shows as such, and one that isn't opens as a release to get. */
export const albumParams = (artist: string | null | undefined, title: string) => ({
  artist: artist?.trim() || "-",
  title,
})
