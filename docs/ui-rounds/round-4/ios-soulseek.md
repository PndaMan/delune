# Round 4: iPhone Soulseek and Uploads (2026-12-20)

Rebuilt from the body of PR #109; the original notes were lost. Graded from code first, then the
`ios-screenshots` artifact of CI run 50591371293.

| Screen | Before | After |
|---|---|---|
| iOS Soulseek | 7 | 8 |
| iOS Soulseek offline | 7 | 8 |
| iOS Uploads | 7 | 8 |

### Changes

- Header: the moon and username, or one word (Reconnecting, Stopped, in red with the server's reason)
  instead of a sentence.
- Sharing, uploading, downloading and port are glyph rows at the end, like web.
- Uploads: "Sending now" at the top, only while something moves; two-line rows with speed on the right;
  figures don't wrap.
- Only `PeopleRows.swift` and `UploadsRows.swift` changed.

### Decisions taken

- Status rows go last, matching web.
- Sent and received only on Uploads; figures drop the words, VoiceOver still reads them.
- Section headers: "Top people", "Top albums".
