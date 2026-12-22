// Pages that get missing, odd or failed data draw an empty or error state instead of throwing.
import { describe, expect, test } from "bun:test"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import type { ReactNode } from "react"
import { renderToString } from "react-dom/server"

import { AlertsPanel } from "@/components/alerts-panel"
import { ConnectionsForm } from "@/components/connections-form"
import { RouteError } from "@/components/route-error"
import { UnplayedPanel } from "@/components/unplayed-panel"
import { readAlertSettings } from "@/lib/alerts"
import { readSetupStatus } from "@/lib/setup"
import { readUnplayed, UNPLAYED_KEY } from "@/lib/unplayed"

const odd: unknown[] = [undefined, null, [], {}, "nope", 3, { albums: null, devices: "x", locked: null }]

function draw(node: ReactNode, seed: (client: QueryClient) => void = () => {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  seed(client)
  return renderToString(<QueryClientProvider client={client}>{node}</QueryClientProvider>)
}

describe("reading what the server sent", () => {
  test("notification settings", () => {
    for (const raw of odd) {
      const s = readAlertSettings(raw)
      expect(s.devices).toEqual([])
      expect(s.muted).toEqual([])
    }
    expect(readAlertSettings({ ntfy: "https://ntfy.sh/x", devices: [{ id: "d1", label: "Phone", added_at: 1 }, null] }).devices).toHaveLength(1)
  })
  test("connections", () => {
    for (const raw of odd) expect(readSetupStatus(raw).locked).toEqual({ library: false, soulseek: false, navidrome: false })
    expect(readSetupStatus({ library_dir: "/music", locked: { library: true } }).locked.library).toBe(true)
  })
  test("never played", () => {
    for (const raw of odd) expect(readUnplayed(raw).albums).toEqual([])
    expect(readUnplayed({ albums: [{ id: "a", folder: "f", bytes: 1 }, { id: 2 }, null] }).albums).toHaveLength(1)
  })
})

const me = { username: "aidan", admin: true, role: "admin", permissions: { settings: true, delete: true, manage: true }, preferences: {}, appearance: {} }
const failed = (client: QueryClient, key: unknown[]) =>
  client.getQueryCache().build(client, { queryKey: key }).setState({ status: "error", error: new TypeError("Failed to fetch"), fetchStatus: "idle" })
const withMe = (client: QueryClient) => client.setQueryData(["session"], me)

describe("pages with missing or failed data", () => {
  test("notifications: every odd answer still draws the form", () => {
    for (const raw of odd) {
      const html = draw(<AlertsPanel />, (c) => (withMe(c), c.setQueryData(["notifications", "settings"], readAlertSettings(raw))))
      expect(html).toContain("ntfy")
    }
  })
  test("notifications: a failed load offers Try again", () => {
    const html = draw(<AlertsPanel />, (c) => (withMe(c), failed(c, ["notifications", "settings"])))
    expect(html).toContain("Try again")
  })
  test("connections: an answer with nothing in it draws all three", () => {
    for (const raw of odd) {
      const html = draw(<ConnectionsForm status={readSetupStatus(raw)} />, withMe)
      expect(html).toContain("Music folder")
    }
  })
  test("never played: odd answers read as empty, a failure says so", () => {
    for (const raw of odd) expect(draw(<UnplayedPanel />, (c) => c.setQueryData(UNPLAYED_KEY, readUnplayed(raw)))).toContain("Everything gets played")
    expect(draw(<UnplayedPanel />, (c) => failed(c, UNPLAYED_KEY))).toContain("delune")
  })
  test("a page that throws keeps a way back", () => {
    const html = draw(<RouteError error={new TypeError("x is undefined")} reset={() => {}} info={{ componentStack: "" }} />)
    expect(html).toContain("Try again")
    expect(html).toContain("This page didn&#x27;t load")
    expect(html).not.toContain("undefined")
  })
})
