/**
 * What gets copied or shared when someone is given a password. Short on purpose: who,
 * where to sign in, the password. Kept free of React so `bun test` can check it.
 */
import type { ServerSettings } from "@/lib/api.generated"

export type Addresses = Pick<ServerSettings, "public_url" | "navidrome_url" | "ios_app_url">

/** After an invite: every address they might sign in at, then their login. */
export function inviteMessage({
  name,
  username,
  password,
  addresses,
  fallbackUrl,
}: {
  name: string
  username: string
  password: string
  addresses: Addresses
  /** Where delune is open now, for when no public address is set. */
  fallbackUrl: string
}): string {
  const delune = addresses.public_url || fallbackUrl
  return [
    `${name}, you're in.`,
    `delune: ${delune}`,
    addresses.navidrome_url && `Navidrome: ${addresses.navidrome_url}`,
    addresses.ios_app_url && `iPhone app: ${addresses.ios_app_url}`,
    `Open in the app: ${connectLink(delune)}`,
    `Username: ${username}`,
    `Password: ${password}`,
  ]
    .filter(Boolean)
    .join("\n")
}

/** `delune://connect?server=<address>`: a tap opens the iPhone app with the address filled in. */
export function connectLink(server: string): string {
  return `delune://connect?server=${encodeURIComponent(server.trim())}`
}

/** After a reset: Navidrome's address (or delune's), then the login. */
export function resetMessage({
  name,
  username,
  password,
  addresses,
  fallbackUrl,
}: {
  name: string
  username: string
  password: string
  addresses: Addresses
  fallbackUrl: string
}): string {
  const where = addresses.navidrome_url
    ? `Navidrome: ${addresses.navidrome_url}`
    : `delune: ${addresses.public_url || fallbackUrl}`
  return [`${name}, your password is new.`, where, `Username: ${username}`, `Password: ${password}`].join("\n")
}

/** Whether this browser can hand text to the system share sheet. */
export function canShareText(nav: Pick<Navigator, "share" | "canShare"> | undefined): boolean {
  if (!nav || typeof nav.share !== "function") return false
  return typeof nav.canShare !== "function" || nav.canShare({ text: "x" })
}
