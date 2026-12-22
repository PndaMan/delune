import { beforeEach, describe, expect, test } from "bun:test"

import { currentToasts, dismiss, flushUndoables, toast, undoable } from "@/lib/toast"

const tick = () => new Promise((resolve) => setTimeout(resolve, 0))

function removal(message = "Removed") {
  const log: string[] = []
  let list = ["a", "b"]
  undoable({
    message,
    apply: () => {
      list = list.filter((x) => x !== "a")
      log.push("apply")
    },
    revert: () => {
      list = ["a", ...list]
      log.push("revert")
    },
    commit: async () => {
      log.push("commit")
    },
  })
  return { log, list: () => list }
}

/** What the toaster's button does: the action, then close. */
function tapAction() {
  const last = currentToasts().at(-1)
  last?.action?.run()
  if (last) dismiss(last.id)
}

beforeEach(() => {
  flushUndoables()
  for (const t of currentToasts()) dismiss(t.id)
})

describe("undoable", () => {
  test("acts at once, with Undo, and tells the server only when the toast goes", async () => {
    const r = removal()
    expect(r.list()).toEqual(["b"])
    expect(currentToasts().at(-1)?.action?.label).toBe("Undo")
    await tick()
    expect(r.log).toEqual(["apply"])
    dismiss(currentToasts().at(-1)!.id)
    await tick()
    expect(r.log).toEqual(["apply", "commit"])
  })

  test("Undo puts it back and never commits", async () => {
    const r = removal()
    tapAction()
    flushUndoables()
    await tick()
    expect(r.list()).toEqual(["a", "b"])
    expect(r.log).toEqual(["apply", "revert"])
  })

  test("leaving the page sends what's waiting", async () => {
    const r = removal("Cleared")
    flushUndoables()
    await tick()
    expect(r.log).toEqual(["apply", "commit"])
  })

  test("a fourth toast pushes an undoable one out, and it happens then", async () => {
    const r = removal("Deleted")
    toast("one")
    toast("two")
    toast("three")
    await tick()
    expect(r.log).toEqual(["apply", "commit"])
  })

  test("a failed commit puts it back and says why", async () => {
    let list = ["a"]
    const errors: unknown[] = []
    undoable({
      message: "Removed",
      apply: () => {
        list = []
      },
      revert: () => {
        list = ["a"]
      },
      commit: () => Promise.reject(new Error("no")),
      onError: (error) => errors.push(error),
    })
    flushUndoables()
    await tick()
    expect(list).toEqual(["a"])
    expect(errors).toHaveLength(1)
  })
})
