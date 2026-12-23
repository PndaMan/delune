import SwiftUI

// Settings save as they change (round 9 C; web: components/save-state.tsx, lib/autosave.ts): the
// control shows the change at once and the server hears straight away. Success is silent, since
// the control already says it; a field shows a small tick for a moment. A failure puts the old value
// back and leaves one line with the reason and Try again. No Save buttons, no "Saved" banners.

/// The reason a change didn't stick, and one way to send it again.
struct SaveErrorRow: View {
    let message: String
    var retry: (() -> Void)? = nil

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.s) {
            Text(message)
                .font(.plex(.footnote))
                .foregroundStyle(.danger)
                .frame(maxWidth: .infinity, alignment: .leading)
            if APIError.isOutdatedLine(message) {
                ServerVersionLink()
                    .font(.plex(.footnote, weight: .semibold))
                    .foregroundStyle(.ink)
                    .buttonStyle(.plain)
                    .frame(minHeight: 44)
            } else if let retry {
                Button("Try again", action: retry)
                    .font(.plex(.footnote, weight: .semibold))
                    .foregroundStyle(.ink)
                    .buttonStyle(.plain)
                    .frame(minHeight: 44)
            }
        }
        .accessibilityElement(children: .contain)
    }
}

/// A text field that saves when you press Return or leave it, not on every key (Apple Settings).
/// It follows the saved value, so a refused change snaps back.
struct CommitTextField: View {
    let placeholder: String
    let value: String
    /// `.vertical` grows to more lines; Return then adds a line, so leaving the field saves.
    var axis: Axis = .horizontal
    var onCommit: (String) -> Void

    @State private var text: String
    @FocusState private var focused: Bool

    init(_ placeholder: String, value: String, axis: Axis = .horizontal, onCommit: @escaping (String) -> Void) {
        self.placeholder = placeholder
        self.value = value
        self.axis = axis
        self.onCommit = onCommit
        _text = State(initialValue: value)
    }

    var body: some View {
        TextField(placeholder, text: $text, axis: axis)
            .focused($focused)
            .submitLabel(.done)
            .onSubmit(commit)
            .onChange(of: focused) { _, now in if !now { commit() } }
            .onChange(of: value) { _, saved in if !focused { text = saved } }
    }

    private func commit() {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed != value { onCommit(trimmed) }
    }
}

/// A field's quiet "it saved": a tick that shows for a moment after `at`, fading in 150 ms.
struct SavedTick: View {
    let at: Date?
    var saving = false

    @State private var shown = false

    var body: some View {
        Group {
            if saving {
                InlineSpinner(.small)
            } else {
                Image(systemName: "checkmark")
                    .font(.glyph(.footnote, weight: .semibold))
                    .foregroundStyle(.statusGood)
                    .opacity(shown ? 1 : 0)
                    .animation(.easeOut(duration: 0.15), value: shown)
            }
        }
        .frame(width: 18)
        .task(id: at) {
            guard at != nil else { return }
            shown = true
            // How long the tick stays, not a wait on anything.
            try? await Task.sleep(for: .milliseconds(1400))
            shown = false
        }
        .accessibilityLabel(shown ? "Saved" : "")
        .accessibilityHidden(!shown && !saving)
    }
}
