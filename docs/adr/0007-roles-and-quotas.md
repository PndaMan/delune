# 0007 — Roles, quotas and managing Navidrome accounts

- **Status:** Accepted
- **Date:** 2026-12-16
- **Supersedes:** points 3 and 5 of [0006](0006-navidrome-accounts.md)

## Context

ADR 0006 gave everyone who isn't a Navidrome admin four switches. One of them,
`manage`, covered approving requests, deleting from the library, managing people
and every server setting at once. In practice people want to hand out some of that:
a friend who tidies the library or approves requests shouldn't also be able to change
the Soulseek connection or make themselves an admin. People also asked for limits on
how much one person downloads, and for adding and removing people without opening
Navidrome.

## Decision

1. **`manage` is split** into explicit permissions, each checked where it matters:
   - `approve`: approve or decline requests, import or reject other people's
     downloads, and see everyone's downloads, hunts, wishlist, follows and requests.
   - `delete`: tidy and trash the library (library health, restoring from the trash),
     and cancel or remove other people's downloads, hunts, wishlist items and follows.
   - `people`: see People, change other members' permissions and quotas, sign them
     out, and change the member defaults.
   - `settings`: every server settings endpoint: sharing, transfers, automation,
     naming, import options, connections, the external downloader, diagnostics,
     "imports need approval", and plain-http ntfy addresses.
   - `soulseek`: chat as delune's Soulseek account, and the uploads view.

   `search`, `download`, `request` and `skip_approval` stay. `manage` is still sent,
   as `settings || people`, so older clients keep working. A stored record with
   `manage: true` and none of the new fields reads as every new permission, and
   accounts are rewritten in the new form when delune starts.
2. **Roles are presets, not a second model.** Admin (a Navidrome admin: everything,
   locked), Manager (everything but settings), Member (search, download, request) and
   Listener (request only). Any other combination reads as Custom.
   `PUT /api/v1/users/{u}/role` sets the switches.
3. **Quotas** per person: albums per rolling seven days, and albums on the way at once
   (`null` is no limit; admins have none). They're counted from the download jobs and
   album hunts delune already keeps: a hunt and its downloads are one album, failed or
   cancelled downloads don't count towards the week, and uploads never count. Every
   path that starts a download or hunt for someone checks their quota first and
   answers `403` with code `quota` ("You've had 10 albums this week", "3 already on
   the way"). The wishlist waits for room instead of failing. Approving a request
   doesn't count against the approver, and starting someone else's stopped download
   again counts against nobody.
4. **Member defaults** (permissions and quota) are a server setting that replaces the
   fixed first-sign-in permissions.
5. **People are Navidrome's accounts.** delune lists them with Navidrome's own API
   (`GET /api/user`), so permissions and quotas can be set before someone first signs
   in. Admins can invite (`POST /api/user`), change who is an admin
   (`PUT /api/user/{id}`, sending back the whole account with `isAdmin` changed, as
   Navidrome replaces accounts on update) and remove people (`DELETE /api/user/{id}`).
   The account delune is configured with must be a Navidrome admin for this. An invite
   password must be at least 8 characters; it goes straight to Navidrome and is never
   logged or kept. Someone removed in Navidrome, by delune or directly, is signed out
   of delune on the next check (every 20 seconds, and whenever People is opened).
6. **Escalation rules, deny by default.** Holders of `people` who aren't admins may
   only switch on or off permissions they hold themselves, may never change `people`
   or `settings` on anyone (only Navidrome admins can), and can't edit themselves,
   admins, or anyone else who holds `people`. Only Navidrome admins can invite,
   remove, or change who is an admin, and never for themselves. Open mode is
   unchanged: its single user is the admin.

## Consequences

- A manager can run day-to-day things without being able to reach the server's
  settings or make anyone more powerful than themselves.
- Quotas follow the records delune keeps. Someone who deletes their own finished
  download frees that album from their weekly count; finished downloads are otherwise
  kept for 60 days, well past the window.
- Listing people and the 20-second check sign in to Navidrome's own API each time,
  which counts towards Navidrome's sign-in rate limit for delune's address. When the
  own API can't be used (delune's account isn't an admin), delune falls back to
  `getUser` per known person, which still notices admins changing and people being
  removed, but can't list people who haven't signed in.
- Usernames `approval` and `defaults` can't be managed by name through
  `/api/v1/users/{u}`, because those paths are settings.
