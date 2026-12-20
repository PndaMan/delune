import { createCn } from "cn/config"

/** The type roles in index.css (`type-body` and so on), mirroring iOS `TypeRole`. */
export const TYPE_ROLES = [
  "hero",
  "display",
  "title",
  "section",
  "headline",
  "row-title",
  "body",
  "detail",
  "footnote",
  "caption",
] as const

/** Class merging that knows a `type-*` role is a font size, so a caller's role replaces a default one. */
export const cn = createCn({
  extend: { classGroups: { "font-size": [{ type: [...TYPE_ROLES] }] } },
})
