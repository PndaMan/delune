import { expect, test } from "bun:test"

import { asTitle } from "@/lib/format"

test("a one-sentence line loses its full stop as a title", () => {
  expect(asTitle("Can't reach delune.")).toBe("Can't reach delune")
  expect(asTitle("Soulseek isn't connected.")).toBe("Soulseek isn't connected")
  expect(asTitle("That didn't work. Try again.")).toBe("That didn't work. Try again.")
  expect(asTitle("Nobody is sharing it")).toBe("Nobody is sharing it")
})
