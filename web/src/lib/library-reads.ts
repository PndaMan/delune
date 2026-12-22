import type { LibraryHealth, LibraryStorage, LibraryTags } from "@/lib/api.generated"

/**
 * The library panels' answers, read so a missing list or field leaves that part empty instead of
 * throwing the whole page (as `readUnplayed` does). The real server always sends every field; an
 * older server, a proxy or a half-written response may not.
 */
type Raw = Record<string, unknown>

const object = (raw: unknown): Raw => (raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Raw) : {})
const list = <T>(value: unknown): T[] => (Array.isArray(value) ? value.filter((v) => v && typeof v === "object") : [])
const num = (value: unknown, fallback = 0) => (typeof value === "number" && Number.isFinite(value) ? value : fallback)
const numOrNull = (value: unknown) => (typeof value === "number" && Number.isFinite(value) ? value : null)
const text = (value: unknown) => (typeof value === "string" ? value : null)
const progress = (value: unknown) => (value && typeof value === "object" ? (value as LibraryHealth["progress"]) : null)

export function readLibraryHealth(raw: unknown): LibraryHealth {
  const v = object(raw)
  return {
    albums: num(v.albums),
    tracks: num(v.tracks),
    findings: list(v.findings),
    trash: list(v.trash),
    trash_days: num(v.trash_days, 30),
    ignored: num(v.ignored),
    checking: v.checking === true,
    checked_at: numOrNull(v.checked_at),
    error: text(v.error),
    progress: progress(v.progress),
    partial: list(v.partial),
  }
}

export function readLibraryTags(raw: unknown): LibraryTags {
  const v = object(raw)
  return {
    albums: num(v.albums),
    findings: list<LibraryTags["findings"][number]>(v.findings).map((f) => ({
      ...f,
      changes: Array.isArray(f.changes) ? f.changes : [],
    })),
    unmatched: num(v.unmatched),
    checking: v.checking === true,
    checked_at: numOrNull(v.checked_at),
    error: text(v.error),
    progress: progress(v.progress),
  }
}

export function readLibraryStorage(raw: unknown): LibraryStorage {
  const v = object(raw)
  return {
    ...(v as Partial<LibraryStorage>),
    library_bytes: numOrNull(v.library_bytes),
    disk_bytes: numOrNull(v.disk_bytes),
    disk_free_bytes: numOrNull(v.disk_free_bytes),
    people: list(v.people),
    biggest: list(v.biggest),
    measured_at: num(v.measured_at),
  } as LibraryStorage
}
