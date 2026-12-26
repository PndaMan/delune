# Problem reports

When something goes wrong in the iPhone app, a report tells whoever fixes delune what the
app and the server were doing. It goes **only to your own server**. Nothing is sent to
Apple, to delune's makers or anywhere else.

If you build delune yourself and also have [Moth](https://github.com/PndaMan/moth) on your phone, signed by the same
team, Moth gets these events while it records your screen, and more than a report holds: taps, screen titles, the
app's log lines and what the server answered to a refused request. For everyone else that part of the app does nothing.

## When one is sent

- **You press Report a problem**: your picture → About. One optional line of what went wrong.
- **You take a screenshot in a TestFlight build**, which is how TestFlight feedback starts.
  TestFlight can't carry a log, so the app sends its half to your server by itself. Only an
  admin's phone does this; anyone else has the button. App Store and sideloaded builds never do.

Without a connection the report waits on the phone (five at most, for a week) and goes when
the server is back. The button isn't there on a server older than problem reports.

## What it holds

- The last 200 things the app did: screens opened, requests (method, path pattern, status,
  time), errors shown (their code and where in the app's code), and the app coming and going.
- The app's version and build, the iOS version and the iPhone model.
- The last crash or hang iOS told the app about, as numbers and code addresses.
- What you wrote, exactly as you wrote it.

The server adds who sent it, its own version and commit, and what it logged from five minutes
before to one minute after.

Left out everywhere: titles, search words, names, addresses, tokens and message text. A path
reads `/downloads/{id}/review`, a log line `hunt found no complete copy id=… options=3`. The
server checks what the app sent and drops anything that isn't shaped like a code.

## Where it goes

`reports/` in the [data folder](../reference/data-folder.md), readable only by delune: at most
100 reports, the oldest dropped first. Backups made with `delune snapshot` leave them out. Only
admins can read them. Anyone signed in can send ten in ten minutes, 64 KB each.

## Reading them

`delune` on any machine that reaches the server. It uses the
[terminal client's](terminal.md) sign-in, so run `delune tui <server>` there once as an admin.

```sh
delune reports                                            # the list, newest first
delune reports show <id>                                  # one, app and server in one timeline
delune reports --near 2026-12-24T10:11:12Z --build 57     # the ones for a piece of feedback
```

`--json` prints any of these as JSON. Times are UTC.

**Matching TestFlight feedback.** Feedback has a time and a build number, and so does a report.
`--near` takes the reports from within ten minutes of that time, nearest first, because feedback is
stamped when it's sent and the report when the screenshot was taken.
`scripts/tf-feedback-fetch.sh` prints the command to run beside each piece of delune's feedback.
