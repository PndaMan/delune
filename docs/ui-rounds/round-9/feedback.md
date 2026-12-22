# Feedback building blocks (round 9, 2026-12-22)

One set of pieces on web and iOS for "something is happening", "it worked", "it failed" and "take it back".
Areas B and C build on these; keep the names stable. Patterns come from Apple Mail and Photos (delete, then
Undo, no question), Apple Music (skeleton shelves and tracklists, silent success), Spotify (one toast, one
action) and the HIG pages on Loading, Feedback and Playing haptics.

## The pieces

| Need | Web | iOS |
|---|---|---|
| A screen or section is loading | `LoadingState` (`shape` rows, tiles or lines) or `SkeletonRows`, `SkeletonTiles`, `SkeletonHeader`, `SkeletonLines` from `components/ui/skeleton.tsx` | `LoadingState(.rows / .tiles / .header, inList:)` or `SkeletonRows`, `SkeletonTiles`, `SkeletonHeader`, `.skeletonPulse()` from `UI/Components/Skeleton.swift` |
| A control is waiting on its call | `<Spinner />` in place of the button's icon; `<Spinner icon={RefreshCw} spinning={x} />` for a refresh icon; `SPIN` for an icon already in a variable | `InlineSpinner(.small, tint: .onBrand)` in place of the label |
| Something failed | `toast(errorText(e), "error")`, or the screen's `ErrorState` with Try again | `Toasts.shared.error(message)`, or `ErrorState(error) { retry }` |
| A reversible removal | `undoable({...})` in `lib/toast.ts`; `useUndoableRemoval` in `lib/removal.ts`; `useUndoableRemoveDownload` | `Toasts.shared.undoable(...)`; `Removals.shared.runWithUndo(...)`; `DownloadsModel.removeWithUndo` |
| A significant result elsewhere | `toast(message, "info", { label: "Open", run })` | `Toasts.shared.show(message, action: ("Open", run))` |
| A setting changed (round 9 C) | `useAutosave` (`lib/autosave.ts`); `CommitField`, `SavedTick`, `SaveError` from `components/save-state.tsx` | `CommitTextField`, `SavedTick`, `SaveErrorRow` from `UI/Components/SaveState.swift` |
| A row that opens something | the row's own hover and `active:` wash | `.buttonStyle(.row)`: Apple's list highlight while pressed, dimmed when disabled |
| A physical moment | none | `Haptics` (below) |

### Skeletons

- Placeholders sit in the final layout, in the shape of what comes: a list row is art plus a title and a detail
  line at the real row height (56 with art, 44 without), a tile is square art with a title and a year, a header
  is the cover, the title block and the one action. Later rows fade, so a short list doesn't look like six empty
  results.
- They breathe slowly (web `animate-pulse`, iOS 1.2 s) and hold still under Reduce Motion. Screen readers hear
  one "Loading".
- `LoadingState` is a skeleton now on both platforms, so every screen that used the centred moon got rows. The
  moon stays for empty and error states only. On iOS, inside a `List` row (`titleRow()`, `flatListRow()`), pass
  `inList: true`: the row already has the page margin.

### Spinners

Only inside the control that waits, never on a page: Apple's Loading page reserves spinners for short,
local waits. A button keeps its width and swaps its icon for the spinner. `web/test/feedback.test.ts` rejects a
bare `animate-spin` on web and a bare `ProgressView()` on iOS (a determinate `ProgressView(value:)` is a
progress bar, which is fine).

### Toasts

- One at a time on iOS, at most three on web; one action at most. Bottom of the screen, just above the tab bar;
  in a sheet, at the sheet's bottom (`glassSheet` hosts its own). Swipe down or × to close.
- Six seconds with an action, 3.5 s without. Errors always say why.
- Silent success is the default. No "Saved!", no "Done!". A toast for success only when the result is somewhere
  the person can't see (an import finished, a follow that changes what lands on the wishlist).

### Undo instead of confirmation

`undoable` (web) and `Toasts.shared.undoable` (iOS) are Mail's delete:

1. the change shows at once (`apply`);
2. a toast says what happened in a word or two, with Undo, for six seconds;
3. the server hears about it only when the toast goes: it timed out, it was closed, another toast pushed it out,
   or the page or app left the foreground (`pagehide` on web, `Toasts.shared.flush()` on iOS);
4. Undo runs `revert` and the server never hears anything; a failed commit reverts and says why.

While Undo is offered, refetches and live updates leave the item out (web: a query-cache filter; iOS:
`Removals.pending` and `InboxModel.hiding`). Keep a confirmation only for loss nobody expects, or that Undo
can't cover (signing out, unlinking an account, deleting a playlist on Navidrome).

### Haptics (iOS)

`Haptics` has five feelings, each with Apple's meaning. Nothing plays on an ordinary tap, a navigation, a search
submit or a scroll.

| Call | When |
|---|---|
| `Haptics.success()` | an async result worth feeling: an import finished, a hunt found its album, pairing worked, a review accepted |
| `Haptics.warning()` | done, but not as hoped: a partial album, nothing found |
| `Haptics.error()` | a call failed and the screen says why (`Toasts.shared.error` plays it) |
| `Haptics.selection()` / `.sensoryFeedback(.selection, trigger:)` | a picker, segmented control, filter or toggle moved |
| `Haptics.impact()` | a physical moment: a swipe past its threshold, a pull to refresh, a row leaving (an undoable removal), a download starting under the finger |

`Haptics.light()` is the old name for `impact()`; one file an open PR edits still calls it. The check counts it.

### Pressed and disabled

- Web `Button`: every variant has rest, hover (pointer only), pressed (`active:`, a step darker and a pixel down)
  and disabled (`disabled:`, `data-disabled:` and `aria-disabled:` at half opacity, no pointer). A waiting
  button sets `aria-busy` and shows `<Spinner />`.
- iOS: system glass styles bring their own pressed and disabled looks. Whole-row buttons use `.buttonStyle(.row)`.

### Optimistic

Safe, reversible, cheap to roll back: likes, follows and unfollows, stars, queue changes, starts (already in
`lib/optimistic.ts`). The new state shows at once with no spinner; a failure rolls back with an error toast.
Follow and unfollow on web are optimistic now (unfollow used to wait with a spinner).

## Which action gets which feedback

| Action | Feedback | Borrowed from |
|---|---|---|
| Open any screen | skeleton in its layout, no spinner | Apple Music, Spotify Home |
| Search | the copies' rows as skeletons, the moon and count in the status line | Apple Music search |
| Tap Download, Import, Request | the button's own spinner, then the row's inline status | Mail send, HIG Feedback |
| Download progress | inline in the row and on the cover, never a toast | Helmarr, Mail |
| Delete a download in Review, remove a recently imported album | gone at once, "Deleted" / "Removed" with Undo | Mail, Photos |
| Delete or clear notifications | gone at once, "Deleted" / "Cleared" with Undo | Mail, Notification Centre |
| Hide a person's results | gone at once, "Hiding vinylghost" with Undo | Spotify "Hide song" |
| Follow, unfollow, keep complete | the button flips at once; one toast says what following does | Spotify Liked Songs |
| A filter, picker or toggle | `selection` haptic on iOS | iOS pickers |
| Import finished, hunt landed | `success` haptic; a toast only if it happened off screen | HIG haptics |
| Anything failed | error toast or inline line with the reason, and Try again where it helps; `error` haptic | HIG Feedback |
| Offline | one quiet banner (iOS under the top bar); lists keep what they had | Apple Music offline |

## The check

`web/test/feedback.test.ts` in `bun test`:

1. no bare `animate-spin` (web) or `ProgressView()` (iOS) outside `Spinner`/`InlineSpinner`, and no
   `Haptics.light()`, beyond a baseline for files open PRs were editing (counts only go down);
2. `LoadingState` renders skeletons on both platforms; the three skeleton shapes exist on both, and hold still
   under Reduce Motion;
3. haptics go through `Haptics`' five calls or `.sensoryFeedback` with the same five; no feedback generators
   elsewhere;
4. Undo exists on both platforms, the web toaster runs Undo before it closes, and iOS flushes on background and
   hosts toasts in sheets;
5. every web button variant has a pressed (`active:`) look and the base has disabled looks.

`web/src/lib/undo.test.ts` covers `undoable`: it acts at once, commits only when the toast goes, Undo never
commits, leaving the page commits, a fourth toast commits the oldest, and a failed commit reverts.

## Left in the baseline

Files open PRs were editing (#142, #152, #155) keep their spinners until those merge: the round 9 B and C
agents swap them and lower the lines. A few non-PR files keep a page-level `ProgressView()` that needs a
skeleton designed for it (Requests, Identify, Pairing, the Soulseek user page, account devices, server address);
those belong to areas B and C.
