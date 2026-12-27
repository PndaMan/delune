// An album spelt two ways, as the server sends it (the iPhone's fixture, written by the
// server's tests): the row says so, shows no fix of its own, and each name's fix is
// shown as picking that name does it.
import { describe, expect, test } from "bun:test"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import type { ReactNode } from "react"
import { renderToString } from "react-dom/server"

import { askLine, rowTitle, SpeltPlans } from "@/components/split-albums-panel"
import type { LibrarySplits } from "@/lib/api.generated"

const splits = JSON.parse(
  readFileSync(join(import.meta.dir, "../../ios/DeluneTests/Fixtures/library-splits.json"), "utf8"),
) as LibrarySplits
const spelt = splits.findings.find((f) => f.spellings.length > 0)!

function draw(node: ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } })
  return renderToString(<QueryClientProvider client={client}>{node}</QueryClientProvider>)
}

describe("an album spelt two ways", () => {
  test("the fixture has one, with a plan per name and no fix of its own", () => {
    expect(spelt.spellings).toHaveLength(2)
    expect(spelt.plans.map((p) => p.spelling)).toEqual(spelt.spellings)
    expect(spelt.changes).toEqual([])
    expect(spelt.into).toBeNull()
  })
  test("its row says spelt two ways, not maybe two albums", () => {
    expect(askLine(spelt)).toBe("Spelt two ways")
    expect(askLine({ ...spelt, spellings: [], plans: [] })).toBe("Maybe two albums of one name")
  })
  test("each name shows its own fix: its folder and its tracks", () => {
    const html = draw(<SpeltPlans finding={spelt} />)
    for (const plan of spelt.plans) {
      expect(html).toContain(plan.spelling)
      expect(html).toContain(plan.into!)
    }
  })
  test("its title names both until a name is hovered or picked, then that name", () => {
    expect(rowTitle(spelt, null)).toBe(spelt.album)
    for (const name of spelt.spellings) {
      expect(spelt.album).toContain(name)
      expect(rowTitle(spelt, name)).toBe(name)
    }
    expect(rowTitle(spelt, "Something else")).toBe(spelt.album)
  })
})
