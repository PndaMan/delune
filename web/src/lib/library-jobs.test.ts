import { describe, expect, test } from "bun:test"

import type { LibraryJob } from "@/lib/api.generated"
import { jobEnded } from "@/lib/library-jobs"

const job = (state: LibraryJob["state"], extra: Partial<LibraryJob> = {}): LibraryJob => ({
  id: "lj-1",
  kind: "health-fix",
  state,
  label: "Kept the best copy of Kid A",
  items: ["f1"],
  progress: null,
  fixed: 0,
  skipped: 0,
  batch: null,
  left: [],
  error: null,
  code: null,
  started_at: 1,
  finished_at: null,
  ...extra,
})

describe("library jobs", () => {
  test("a running job is asked about until it ends, with its batch", async () => {
    const answers = [job("running"), job("done", { fixed: 1, batch: "b1" })]
    const done = await jobEnded(job("running"), async () => answers.shift() ?? job("done"))
    expect(done.batch).toBe("b1")
    expect(answers).toHaveLength(0)
  })

  test("a failed job throws its reason and code", async () => {
    const failed = job("failed", { error: "The album changed since it was checked.", code: "changed" })
    await expect(jobEnded(failed)).rejects.toMatchObject({ code: "changed", message: failed.error })
  })
})
