import { describe, expect, test } from "bun:test"

import { canShareText, inviteMessage, resetMessage } from "@/lib/share-message"

const all = {
  public_url: "https://delune.example.com",
  navidrome_url: "https://music.example.com",
  ios_app_url: "https://testflight.apple.com/join/abc",
}
const none = { public_url: null, navidrome_url: null, ios_app_url: null }

describe("invite message", () => {
  test("who, where, and the login", () => {
    expect(
      inviteMessage({ name: "Sam", username: "sam", password: "maple-orbit-velvet", addresses: all, fallbackUrl: "http://x" }),
    ).toBe(
      [
        "Sam, you're in.",
        "delune: https://delune.example.com",
        "Navidrome: https://music.example.com",
        "iPhone app: https://testflight.apple.com/join/abc",
        "Open in the app: delune://connect?server=https%3A%2F%2Fdelune.example.com",
        "Username: sam",
        "Password: maple-orbit-velvet",
      ].join("\n"),
    )
  })

  test("leaves out what isn't set, and falls back to where delune is open", () => {
    const text = inviteMessage({ name: "Sam", username: "sam", password: "pw-pw-pw-pw", addresses: none, fallbackUrl: "http://10.0.0.2:7474" })
    expect(text).toBe(
      "Sam, you're in.\ndelune: http://10.0.0.2:7474\nOpen in the app: delune://connect?server=http%3A%2F%2F10.0.0.2%3A7474\nUsername: sam\nPassword: pw-pw-pw-pw",
    )
    expect(text).not.toContain("null")
  })
})

describe("reset message", () => {
  test("Navidrome's address and the password", () => {
    expect(resetMessage({ name: "Sam", username: "sam", password: "a-b-c-d-e", addresses: all, fallbackUrl: "http://x" })).toBe(
      "Sam, your password is new.\nNavidrome: https://music.example.com\nUsername: sam\nPassword: a-b-c-d-e",
    )
  })

  test("delune's address without Navidrome's", () => {
    const text = resetMessage({ name: "Sam", username: "sam", password: "a-b-c-d-e", addresses: none, fallbackUrl: "http://x" })
    expect(text).toContain("delune: http://x")
  })
})

describe("share sheet", () => {
  test("only where the browser has one", () => {
    expect(canShareText(undefined)).toBe(false)
    expect(canShareText({ share: undefined, canShare: undefined } as unknown as Navigator)).toBe(false)
    expect(canShareText({ share: async () => {}, canShare: () => true } as unknown as Navigator)).toBe(true)
    expect(canShareText({ share: async () => {}, canShare: () => false } as unknown as Navigator)).toBe(false)
  })
})
