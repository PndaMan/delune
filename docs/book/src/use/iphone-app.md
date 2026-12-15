# The iPhone app

delune has a native iPhone app: search, playlist import, downloads with live progress,
review and import, the inbox and the wishlist. It's in [`ios/`](https://github.com/PndaMan/delune/tree/main/ios).

## Getting it

- **TestFlight or ad hoc** (signed by the project): iPhone notifications work.
- **AltStore or SideStore**: add the source
  `https://github.com/PndaMan/delune/releases/download/ios-altstore/altstore-source.json`.
  Sideloaded copies are re-signed with your own Apple ID, which Apple doesn't let receive
  delune's pushes, so the app checks in the background instead and shows the same few
  notifications a little later. ntfy (Settings → Notifications) is the instant option there.

## Connecting

In delune on the web, open your profile picture → **Pair a phone** and scan the code with
the iPhone's camera. Or type delune's address in the app and sign in with your Navidrome
account. The app reconnects by itself after network changes, sleep and server restarts.

## Notifications

Only the things that need you reach the phone: an album is ready for review, a download
gave up, and (for people who manage delune) a new request. Tapping one opens that screen.

**Weekly digest.** In the app's settings (or `PUT /api/v1/notifications/digest`), turn on
the weekly digest and the quieter notifications (albums added, new releases, requests
answered) stop arriving one by one on every channel; on Sunday evening one notification
sums up the week. They're still in delune's inbox as they happen.

## Turning on iPhone push for a server

Push needs the APNs key of the Apple team that signed the app. Either:

**The server has the key.** In Apple's developer site, **Keys → +**, tick Apple Push
Notifications service, download the `.p8` and note its key ID. Then give delune:

| Setting | |
|---|---|
| `DELUNE_APNS_KEY_FILE` | path to the `.p8` (or `DELUNE_APNS_KEY` with its contents) |
| `DELUNE_APNS_KEY_ID` | the key's ten-character ID |
| `DELUNE_APNS_TEAM_ID` | the team's ten-character ID |
| `DELUNE_APNS_TOPIC` | the app's bundle ID, default `com.pndaman.delune` |

The log says `iPhone push notifications are on` at startup, or why not.

**Or it goes through a relay.** Whoever holds the key runs a relay; other servers only set
`DELUNE_PUSH_RELAY=https://relay.example.com` (and `DELUNE_PUSH_RELAY_INVITE` if the relay
asks for one). A server registers itself the first time it pushes.

## Running a push relay

```sh
DELUNE_APNS_KEY_FILE=/run/secrets/AuthKey.p8 DELUNE_APNS_KEY_ID=… DELUNE_APNS_TEAM_ID=… \
DELUNE_RELAY_INVITE=some-shared-code \
delune relay --bind 127.0.0.1:7475 --data-dir /var/lib/delune-relay
```

Put HTTPS in front of it (a reverse proxy, Cloudflare Tunnel or Tailscale Funnel). The
relay:

- builds every notification itself from a title, body and in-app link, so servers can't
  send anything else;
- keeps no device tokens and no messages, only which servers registered (with a hash of
  their secret) and how many notifications each sent;
- limits each server to 600 notifications an hour, and registrations to 5 an hour per
  address (100 in all); `DELUNE_RELAY_INVITE` makes registration need a shared code.

What a relay operator can see: the device tokens and notification text passing through.
Only use a relay you trust with album titles.
