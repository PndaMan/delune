# On your phone

The web app is built for phones first.

## The iPhone app

The native app pairs with your delune by QR code: in the web UI, open your profile
picture → **Pair a phone**, and scan the code with the iPhone's camera. The code works
once and for ten minutes; the address under it is the one the phone will use, so
change it if your phone reaches delune somewhere else (your Tailscale name, say).

With ntfy set up for notifications, tapping one opens the right screen in the app
rather than the web UI.

## Install the web app

- **iPhone and iPad:** open delune in Safari → **Share** → **Add to Home Screen**.
- **Android:** open it in Chrome → **⋮** → **Install app**.

It opens full screen, with shortcuts (long-press the icon) for **Search**,
**Wishlist** and **Review**. On Android it shows up in the share sheet: share a
Spotify, Apple Music or Bandcamp link to delune to search for it.

HTTPS is needed to install it — use your [reverse proxy](../connect/reverse-proxy.md)
or [Tailscale](../connect/remote.md).

## Around the app

- The bottom bar has **Search, Downloads, Review, Soulseek** (admins) and **Settings**.
  It steps aside while you type.
- Releases, albums and wishlists open as sheets from the bottom.
- The Review tab shows how many albums are waiting.
- Live updates keep every screen current without refreshing.
