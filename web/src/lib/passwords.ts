/**
 * Three-word passwords, like the server makes (`crates/delune-server/src/passwords.rs`),
 * from the same EFF word list. Kept free of React so `bun test` can check it.
 */

/** Navidrome's and delune's shortest password. */
export const MIN_PASSWORD = 8

/** Fills `bytes` with random numbers and returns it, like `crypto.getRandomValues`. */
export type Random = (bytes: Uint32Array<ArrayBuffer>) => Uint32Array<ArrayBuffer>

/** A random whole number below `n`, without bias, from the browser's secure source. */
function below(n: number, random: Random): number {
  const zone = 2 ** 32 - (2 ** 32 % n)
  const one = new Uint32Array(new ArrayBuffer(4))
  for (;;) {
    const value = random(one)[0]
    if (value < zone) return value % n
  }
}

/** Three words from `words`, joined by hyphens. */
export function threeWords(
  words: readonly string[],
  random: Random = (bytes) => crypto.getRandomValues(bytes),
): string {
  if (words.length === 0) throw new Error("No words to pick from.")
  return Array.from({ length: 3 }, () => words[below(words.length, random)]).join("-")
}

/** The list's words, one per line. */
export function parseWords(text: string): string[] {
  return text.split("\n").map((w) => w.trim()).filter(Boolean)
}

let loaded: Promise<string[]> | null = null

/** The word list, fetched once, on first use. */
export function loadWords(): Promise<string[]> {
  loaded ??= import("./words.txt?raw").then((m) => parseWords(m.default))
  return loaded
}
