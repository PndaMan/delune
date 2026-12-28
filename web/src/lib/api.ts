// Hand-written mirror of delune-core::api and the server routes. Replaced by a
// client generated from the OpenAPI document once utoipa is wired in.

import type { Invite, LibraryOptions, NewPassword, ServerSettings, ServerSettingsUpdate } from "@/lib/api.generated"

/** `POST /api/v1/session/pair-codes`: a one-time code that signs a phone in. */
export type PairCode = { code: string; server: string; expires_at: number; link: string; qr_svg: string }

export type Health = { name: string; version: string; commit: string | null; status: "ok" | "degraded" }

export type Provider =
  | "soulseek"
  | "qobuz"
  | "tidal"
  | "deezer"
  | "youtube-music"
  | "sound-cloud"
  | "bandcamp"
  | "spotify"
  | "apple-music"
  | "music-brainz"

export type EntityKind = "track" | "album" | "artist" | "playlist"

export type Classification =
  | { kind: "empty" }
  | { kind: "text"; query: string }
  | { kind: "link"; provider: Provider; entity: EntityKind; id: string }
  | { kind: "short-link"; provider: Provider }

export type SourceInfo = {
  provider: Provider
  name: string
  role: "peer-to-peer" | "streaming" | "metadata-only"
  enabled: boolean
  order: number | null
}

export type SoulseekState = "not-configured" | "connecting" | "online" | "reconnecting" | "stopped"
export type SoulseekStatus = {
  state: SoulseekState
  username: string | null
  message: string | null
  public_ip: string | null
  listen_port: number | null
  /** Someone on the internet has connected to the port, so it's open. */
  reachable: boolean
  port_mapping: { state: "off" | "mapped" | "failed"; external_ip: string | null; message: string | null }
}

export type Codec = "flac" | "alac" | "wav" | "aiff" | "mp3" | "aac" | "opus" | "vorbis"

export type Quality = {
  codec: Codec
  bit_depth: number | null
  sample_rate: number | null
  bitrate_kbps: number | null
  vbr: boolean
}

export type CandidateFile = {
  path: string
  name: string
  size: number
  audio: boolean
  quality: Quality | null
  quality_label: string | null
  duration_secs: number | null
}

/** How downloads from one Soulseek user have gone before. */
export type PeerHistory = {
  files_done: number
  files_failed: number
  bytes: number
  /** Bytes per second. */
  average_speed: number
  last_seen: number
}

export type Candidate = {
  id: string
  username: string
  folder: string
  title: string
  parent: string | null
  files: CandidateFile[]
  audio_files: number
  total_bytes: number
  duration_secs: number | null
  quality: Quality | null
  quality_label: string | null
  quality_rank: number
  mixed_quality: boolean
  has_cover: boolean
  free_slot: boolean
  avg_speed: number
  queue_length: number
  /** How downloading from this user has gone before, if delune has. */
  peer: PeerHistory | null
}

export type FileStatus =
  "waiting" | "connecting" | "queued" | "starting" | "transferring" | "done" | "failed" | "cancelled"
export type JobStatus = "queued" | "downloading" | "ready" | "failed" | "cancelled" | "imported"
export type ReviewState = "waiting" | "checking" | "ready" | "failed"

export type ReviewTrack = {
  file: string
  destination: string
  title: string
  artist: string
  track: number
  disc: number
  quality: Quality | null
  quality_label: string | null
  duration_secs: number | null
  cutoff_hz: number | null
  suspect_transcode: boolean
  problem: string | null
  replaces: string | null
  skipped: boolean
}

export type ReviewReport = {
  album_artist: string
  album: string
  year: number | null
  tracks: ReviewTrack[]
  cover: string | null
  warnings: string[]
  conflicts: string[]
  library_dir: string | null
  blocked_reason: string | null
  /** What's wrong with it as an album: missing tracks, wrong lengths, mixed quality. */
  faults: string[]
  /** The library folder of part of an album by this name these may be the rest of. */
  maybe_rest_of: string | null
  /** Joining would put two songs at one track: put after the album, these are `first`–`last`. */
  put_after: PutAfter | null
}

export type PutAfter = { folder: string; first: number; last: number }

/** `queued`: a library fix holds the library, so nothing is in yet; it goes in after. */
export type ImportResult = { imported: number; folder: string; scan_started: boolean; queued: boolean }

export type JobFile = {
  path: string
  name: string
  size: number
  status: FileStatus
  bytes: number
  place_in_queue: number | null
  error: string | null
}

export type DownloadJob = {
  id: string
  username: string
  folder: string
  title: string
  parent: string | null
  created_at: number
  status: JobStatus
  files: JobFile[]
  bytes: number
  total_bytes: number
  review: ReviewState
  /** Who started it; null for downloads from before accounts. */
  requested_by: string | null
  /** Folder it was imported to, relative to the library, and when. */
  imported_to: string | null
  imported_at: number | null
  priority: number
  /** Why the job failed, when the files can't say. */
  error: string | null
  /** While held back by the limit on downloads at once: its place in line, from 1. */
  waiting_for_slot: number | null
  /** The album hunt that started it, if one did. */
  hunt_id: string | null
  /** Someone looked at its album faults and wants it anyway. */
  faults_accepted: boolean
  /** Someone said these songs are the rest of the album in this library folder. */
  join_to: string | null
  /** Someone said these songs go after the album in this library folder. */
  put_after: string | null
  /** Looking for another copy in the background; if none turns up, `error` says why. */
  finding_another: boolean  /** The outside downloader's last line, as it printed it, when its fetch got nothing. */
  last_line: string | null
  /** The library album its tracks join, when it was started to fill one in. */
  target_album: TargetAlbum | null
  /** Import was asked for while a library fix held the library; it goes in after. Still `ready`. */
  import_queued: boolean
  /** Why the last import that waited for a library fix didn't go in. */
  import_error: string | null
}

/** A library album a download fills in: its tracks join it whatever edition they name. */
export type TargetAlbum = { artist: string; album: string }

export type DownloadJobRequest = {
  username: string
  folder: string
  title: string
  parent: string | null
  files: { path: string; size: number }[]
  target_album: TargetAlbum | null
}

export type ApiErrorBody = { code: string; message: string }

export type ResolvedTrack = { title: string; artist: string | null; album: string | null; duration_secs: number | null }

/** A pasted link, resolved to what it points at. */
export type ResolvedLink = {
  provider: Provider
  kind: EntityKind
  title: string
  artist: string | null
  album: string | null
  year: number | null
  tracks: ResolvedTrack[]
  query: string
  upc: string | null
  isrc: string | null
  musicbrainz: MusicBrainzMatch | null
}

/** The same release on MusicBrainz, matched by barcode, ISRC or exact name. */
export type MusicBrainzMatch = {
  release_id: string | null
  release_group_id: string
  title: string
  artist: string | null
  original_year: number | null
  matched_by: "barcode" | "isrc" | "name"
}

export type SearchEvent =
  | { type: "resolved"; link: ResolvedLink }
  | { type: "started"; query: string; timeout_secs: number; corrected_from: string | null }
  | { type: "candidates"; items: Candidate[] }
  | { type: "finished"; peers: number; candidates: number }
  | { type: "failed"; error: ApiErrorBody }

export type TokenInfo = { name: string; description: string }

export type NamingOptions = {
  track_padding: number
  multi_disc: "disc-prefix" | "continuous" | "per-disc"
  illegal_replacement: string
  whitespace: "preserve" | "collapse" | "underscore"
  max_component_bytes: number
}

export type NamingPreview =
  { examples: { label: string; path: string }[] } | { error: { position: number; message: string } }

export const PROVIDER_NAMES: Record<Provider, string> = {
  soulseek: "Soulseek",
  qobuz: "Qobuz",
  tidal: "Tidal",
  deezer: "Deezer",
  "youtube-music": "YouTube Music",
  "sound-cloud": "SoundCloud",
  bandcamp: "Bandcamp",
  spotify: "Spotify",
  "apple-music": "Apple Music",
  "music-brainz": "MusicBrainz",
}

export type Permissions = {
  search: boolean
  download: boolean
  skip_approval: boolean
  request: boolean
  approve: boolean
  delete: boolean
  people: boolean
  settings: boolean
  soulseek: boolean
  /** Old clients' view: settings || people. */
  manage: boolean
}

export type Role = "admin" | "manager" | "member" | "listener" | "custom"

/** `null` means no limit. */
export type Quota = { albums_per_day: number | null; at_once: number | null }

export type MemberDefaults = { role: Role; permissions: Permissions; quota: Quota }

export type Me = {
  username: string
  admin: boolean
  permissions: Permissions
  role: Role
  quota: Quota
  albums_today: number
  active: number
  can_import: boolean
  mode: "navidrome" | "open"
  appearance: import("@/lib/appearance").Appearance
  preferences: import("@/lib/appearance").Preferences
  avatar: number | null
  /** The outside downloader, for people who may fetch with it; null for everyone else. */
  external: import("@/lib/api.generated").ExternalDownloader | null
  /** Integrations switched on and connected, in order, for people who may fetch with them. */
  integrations: import("@/lib/api.generated").IntegrationDownloader[]
}

export type Person = {
  username: string
  name: string | null
  admin: boolean
  permissions: Permissions
  role: Role
  quota: Quota
  albums_today: number
  active: number
  last_login: number
  avatar: number | null
  /** Devices they're signed in on. */
  sessions: number
}

export type SessionInfo = { id: string; device: string; created_at: number; last_seen: number; current: boolean }
export type People = { require_approval: boolean; people: Person[]; defaults: MemberDefaults }

export type SoulseekUser = {
  username: string
  exists: boolean
  presence: "online" | "away" | "offline"
  avg_speed: number
  files: number
  folders: number
  country: string | null
  profile: {
    description: string
    has_picture: boolean
    queue_size: number
    slots_free: boolean
    total_uploads: number
  } | null
}

export type ShareFolder = {
  path: string
  files: number
  audio_files: number
  bytes: number
  quality_label: string | null
  quality_rank: number
}

export type ShareTree = {
  username: string
  folders: ShareFolder[]
  private_folders: number
  /** Set when this is delune's saved copy of a favourite's shares; a fresh one is coming. */
  saved_at: number | null
}

/** Fired whenever the server says the session is gone, so the app can show sign-in. */
export const sessionEvents = new EventTarget()

export class ApiError extends Error {
  readonly status: number
  readonly code: string
  constructor(status: number, code: string, message: string) {
    super(message)
    this.status = status
    this.code = code
  }
}

/** What every screen says when delune doesn't answer at all. */
export const OFFLINE_LINE = "Can't reach delune."
const GENERIC_LINE = "Something went wrong. Try again."

/** One short line for a failed request that came without the server's own words. */
export function statusLine(status: number): string {
  if (status === 0) return OFFLINE_LINE
  if (status === 403) return "You don't have permission for that."
  if (status === 404 || status === 410) return "That isn't there any more."
  if (status === 408 || status === 429) return "delune is busy. Try again in a moment."
  // A reverse proxy answers these when delune itself is down.
  if (status === 502 || status === 503 || status === 504) return OFFLINE_LINE
  if (status >= 500) return "Something went wrong on the server."
  return "That didn't work. Try again."
}

/**
 * The line to show for a server error. Most codes carry words written for people; a few carry
 * the Soulseek library's own error after a colon, which nobody needs to read.
 */
export function serverLine(code: string, message: string | undefined, status = 0): string {
  if (code === "soulseek-unavailable" || code === "soulseek-offline") return "Soulseek isn't connected."
  if (code === "soulseek-not-configured") return "Soulseek isn't set up."
  return message?.trim() || statusLine(status)
}

/** Turn a failed response into an ApiError, using the server's message when there is one. */
export async function toApiError(res: Response): Promise<ApiError> {
  if (res.status === 401) sessionEvents.dispatchEvent(new Event("signed-out"))
  try {
    const body = (await res.json()) as Partial<ApiErrorBody>
    if (body.message) return new ApiError(res.status, body.code ?? "error", serverLine(body.code ?? "", body.message, res.status))
  } catch {
    // Not JSON (a proxy's error page, say); fall through.
  }
  return new ApiError(res.status, "http", statusLine(res.status))
}

/** fetch() throws a TypeError when nothing answers; browsers word it differently. */
function isNetworkFailure(error: unknown): boolean {
  return error instanceof TypeError && /fetch|network|load failed/i.test(error.message)
}

/**
 * One short, human line for anything a request or action threw: never a JS, HTTP or JSON
 * description, and never "undefined".
 */
export function errorText(error: unknown): string {
  if (error instanceof ApiError) return error.message.trim() || statusLine(error.status)
  if (isNetworkFailure(error)) return OFFLINE_LINE
  if (error instanceof Error && error.name !== "SyntaxError" && error.name !== "TypeError") {
    const message = error.message.trim()
    // Our own errors are sentences; anything else (a library's, a status dump) isn't shown.
    if (/^[A-Z].*[.!?]$/.test(message) && !/undefined|null|\{|\[object/.test(message)) return message
  }
  return GENERIC_LINE
}

/** Whether a query is worth trying again on its own: not when the server said no. */
export function shouldRetry(failures: number, error: unknown): boolean {
  if (error instanceof ApiError && error.status >= 400 && error.status < 500 && error.status !== 408 && error.status !== 429) {
    return false
  }
  return failures < 2
}

async function request(path: string, init: RequestInit): Promise<Response> {
  try {
    return await fetch(`/api/v1${path}`, init)
  } catch (error) {
    if (isNetworkFailure(error)) throw new ApiError(0, "offline", OFFLINE_LINE)
    throw error
  }
}

async function get<T>(path: string, signal?: AbortSignal): Promise<T> {
  const res = await request(path, { signal, headers: { accept: "application/json" } })
  if (!res.ok) throw await toApiError(res)
  return res.json() as Promise<T>
}

async function send<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await request(path, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw await toApiError(res)
  return (res.status === 204 ? undefined : await res.json()) as T
}

export const api = {
  /** The signed-in person, or null when nobody is. */
  session: async (signal?: AbortSignal): Promise<Me | null> => {
    const res = await request("/session", { signal, headers: { accept: "application/json" } })
    if (!res.ok) throw await toApiError(res)
    return res.json() as Promise<Me | null>
  },
  signIn: (username: string, password: string) => send<Me>("POST", "/session", { username, password }),
  signOut: () => send<void>("DELETE", "/session"),
  people: (signal?: AbortSignal) => get<People>("/users", signal),
  soulseekUser: (username: string, signal?: AbortSignal) =>
    get<SoulseekUser>(`/soulseek/users/${encodeURIComponent(username)}`, signal),
  shareTree: (username: string, signal?: AbortSignal) =>
    get<ShareTree>(`/soulseek/users/${encodeURIComponent(username)}/shares`, signal),
  sharedFolder: (username: string, path: string, signal?: AbortSignal) =>
    get<Candidate>(`/soulseek/users/${encodeURIComponent(username)}/folder?path=${encodeURIComponent(path)}`, signal),
  setPermissions: (username: string, permissions: Permissions) =>
    send<People>("PUT", `/users/${encodeURIComponent(username)}/permissions`, { permissions }),
  setRole: (username: string, role: Exclude<Role, "admin" | "custom">) =>
    send<People>("PUT", `/users/${encodeURIComponent(username)}/role`, { role }),
  setNavidromeAdmin: (username: string, admin: boolean) =>
    send<People>("PUT", `/users/${encodeURIComponent(username)}/navidrome-admin`, { admin }),
  removePerson: (username: string) => send<People>("DELETE", `/users/${encodeURIComponent(username)}`),
  setMemberDefaults: (role: Exclude<Role, "admin" | "custom">, quota: Quota) =>
    send<MemberDefaults>("PUT", "/users/defaults", { role, permissions: null, quota }),
  /** Change only the defaults' limits: the switches go back as they are. */
  setDefaultQuota: (defaults: MemberDefaults, quota: Quota) =>
    send<MemberDefaults>("PUT", "/users/defaults", { role: null, permissions: defaults.permissions, quota }),
  setQuota: (username: string, quota: Quota) =>
    send<People>("PUT", `/users/${encodeURIComponent(username)}/quota`, { quota }),
  /** Navidrome admins only. The password goes in the body, never the address. */
  invite: (invite: Invite) => send<People>("POST", "/users", invite),
  /** Sets a new Navidrome password; `null` lets the server pick three words. */
  resetPassword: (username: string, password: string | null) =>
    send<NewPassword>("POST", `/users/${encodeURIComponent(username)}/password`, { password }),
  serverSettings: (signal?: AbortSignal) => get<ServerSettings>("/settings/server", signal),
  setServerSettings: (update: ServerSettingsUpdate) => send<ServerSettings>("PUT", "/settings/server", update),
  libraryOptions: (signal?: AbortSignal) => get<LibraryOptions>("/library/options", signal),
  setLibraryOptions: (options: LibraryOptions) => send<LibraryOptions>("PUT", "/library/options", options),
  setRequireApproval: (require_approval: boolean) => send<People>("PUT", "/users/approval", { require_approval }),
  signOutPerson: (username: string) => send<People>("DELETE", `/users/${encodeURIComponent(username)}/sessions`),
  devices: (signal?: AbortSignal) => get<SessionInfo[]>("/session/devices", signal),
  signOutDevice: (id: string) => send<SessionInfo[]>("DELETE", `/session/devices/${encodeURIComponent(id)}`),
  signOutOtherDevices: () => send<SessionInfo[]>("POST", "/session/devices/sign-out-others"),
  pairCode: (server: string | null) => send<PairCode>("POST", "/session/pair-codes", { server }),
  health: (signal?: AbortSignal) => get<Health>("/health", signal),
  sources: (signal?: AbortSignal) => get<SourceInfo[]>("/sources", signal),
  soulseek: (signal?: AbortSignal) => get<SoulseekStatus>("/soulseek", signal),
  classify: (q: string, signal?: AbortSignal) => get<Classification>(`/classify?q=${encodeURIComponent(q)}`, signal),
  downloads: (signal?: AbortSignal) => get<DownloadJob[]>("/downloads", signal),
  startDownload: async (request: DownloadJobRequest): Promise<DownloadJob> => {
    const res = await fetch("/api/v1/downloads", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(request),
    })
    if (!res.ok) throw await toApiError(res)
    return res.json() as Promise<DownloadJob>
  },
  /** Start the same release again from the next best person, skipping the ones it failed with. */
  anotherSource: async (id: string): Promise<DownloadJob> => {
    const res = await fetch(`/api/v1/downloads/${encodeURIComponent(id)}/another-source`, { method: "POST" })
    if (!res.ok) throw await toApiError(res)
    return res.json() as Promise<DownloadJob>
  },
  removeDownload: async (id: string): Promise<void> => {
    const res = await fetch(`/api/v1/downloads/${encodeURIComponent(id)}`, { method: "DELETE" })
    if (!res.ok && res.status !== 404) throw await toApiError(res)
  },
  review: async (id: string, signal?: AbortSignal): Promise<ReviewReport | null> => {
    const res = await fetch(`/api/v1/downloads/${encodeURIComponent(id)}/review`, { signal })
    if (res.status === 202) return null
    if (!res.ok) throw await toApiError(res)
    return res.json() as Promise<ReviewReport>
  },
  /** Import an album despite its faults. */
  acceptFaults: (id: string) => send<ReviewReport>("POST", `/downloads/${encodeURIComponent(id)}/accept-faults`),
  /** These songs are the rest of the album the review says they may be the rest of. */
  joinRest: (id: string) => send<ReviewReport>("POST", `/downloads/${encodeURIComponent(id)}/join`),
  putAfter: (id: string) => send<ReviewReport>("POST", `/downloads/${encodeURIComponent(id)}/put-after`),
  importRelease: async (id: string): Promise<ImportResult> => {
    const res = await fetch(`/api/v1/downloads/${encodeURIComponent(id)}/import`, { method: "POST" })
    if (!res.ok) throw await toApiError(res)
    return res.json() as Promise<ImportResult>
  },
  namingTokens: (signal?: AbortSignal) => get<TokenInfo[]>("/naming/tokens", signal),
  namingPreview: async (template: string, options: NamingOptions, signal?: AbortSignal): Promise<NamingPreview> => {
    const res = await fetch("/api/v1/naming/preview", {
      method: "POST",
      signal,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ template, options }),
    })
    if (res.ok || res.status === 422) return res.json() as Promise<NamingPreview>
    throw await toApiError(res)
  },
}
