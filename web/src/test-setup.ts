// Unit tests run without a page. Some modules read one at load (appearance.ts asks for the
// colour scheme), so give them the little they read: a scheme query that never changes.
if (typeof globalThis.window === "undefined") {
  const scheme = { matches: false, addEventListener() {}, removeEventListener() {} }
  Object.assign(globalThis, { window: { matchMedia: () => scheme } })
}
