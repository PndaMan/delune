import SwiftUI

/// How imports are named: a template with fields, what it makes, and a few choices (web:
/// naming-editor). Everything saves as it changes (round 9): a choice at once, the template when
/// you leave it or press Return, and only when it reads. Albums waiting in review are planned again.
struct NamingSettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var saved: NamingSettings?
    /// The template as typed, until it saves.
    @State private var typed: String?
    @State private var tokens: [NamingToken] = []
    @State private var examples: [NamingExample]?
    @State private var invalid = false
    /// Loading failed.
    @State private var error: String?
    /// A change the server refused, and the change to send again.
    @State private var refused: (message: String, change: NamingSettings)?
    @State private var saving = false
    @State private var savedAt: Date?
    @State private var detecting = false
    @State private var detected: DetectedLayout?
    @FocusState private var editingTemplate: Bool

    private var current: NamingSettings? {
        guard var settings = saved else { return nil }
        if let typed { settings.template = typed }
        return settings
    }

    var body: some View {
        SettingsPage("File naming") {
            SettingsLoad(value: current, error: saved == nil ? error : nil, retry: { Task { await load() } }) { settings in
                templateField(settings).flatListRow()
                if !tokens.isEmpty { fieldsMenu.flatListRow() }
                Section {
                    preview.titleRow()
                } header: {
                    SettingsHeader("Your music folder")
                }
                Section {
                    choice("Start from", value: NamingPresets.all.first { $0.template == settings.template }?.label ?? "Your own",
                           options: NamingPresets.all.map { ($0.label, $0.template) }) { typed = nil; edit(\.template, $0) }
                    choice("Track numbers", value: ["1", "01", "001"][max(0, min(2, settings.options.trackPadding - 1))],
                           options: [("1", 1), ("01", 2), ("001", 3)]) { edit(\.options.trackPadding, $0) }
                    choice("Albums on several discs", value: discLabel(settings.options.multiDisc),
                           options: [("2-03", "disc-prefix"), ("15", "continuous"), ("03", "per-disc")]) { edit(\.options.multiDisc, $0) }
                    choice("Spaces in names", value: spaceLabel(settings.options.whitespace),
                           options: [("Keep", "preserve"), ("Tidy", "collapse"), ("Use _", "underscore")]) { edit(\.options.whitespace, $0) }
                    HStack {
                        Text("/ : ? become").font(.plex(.rowTitle)).foregroundStyle(.ink)
                        Spacer()
                        CommitTextField("_", value: settings.options.illegalReplacement) {
                            edit(\.options.illegalReplacement, String($0.prefix(3)))
                        }
                            .multilineTextAlignment(.trailing)
                            .font(.plex(.body))
                            .frame(maxWidth: 80)
                    }
                    .padding(.vertical, Spacing.s)
                    .flatListRow()
                }
                HStack(spacing: Spacing.s) {
                    Button(action: detect) {
                        HStack(spacing: Spacing.xs) {
                            if detecting { InlineSpinner(.mini) } else { Image(systemName: "text.magnifyingglass") }
                            Text("Match my library")
                        }
                    }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
                    .disabled(detecting)
                    if let detected {
                        Text("\(detected.matching) of \(detected.sampled) match")
                            .font(.plex(.footnote))
                            .monospacedDigit()
                            .foregroundStyle(.inkSecondary)
                    }
                }
                .padding(.top, Spacing.l)
                .titleRow()
                if let refused {
                    SaveErrorRow(message: refused.message) { persist(refused.change) }.titleRow()
                }
            }
        }
        .task { await load() }
        .task(id: current) { await refreshPreview() }
    }

    // MARK: Pieces

    private func templateField(_ settings: NamingSettings) -> some View {
        VStack(alignment: .leading, spacing: Spacing.xxs) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
                TextField("Template", text: Binding(get: { settings.template }, set: { typeTemplate($0) }), axis: .vertical)
                    .font(.mono(.body))
                    .foregroundStyle(.ink)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .submitLabel(.done)
                    .lineLimit(1...4)
                    .focused($editingTemplate)
                    .onChange(of: editingTemplate) { _, now in if !now { commitTemplate() } }
                SavedTick(at: savedAt, saving: saving)
            }
            if invalid {
                Label("Check the template", systemImage: "exclamationmark.circle")
                    .font(.plex(.footnote))
                    .foregroundStyle(.danger)
            }
        }
        .padding(.vertical, Spacing.s)
    }

    private var fieldsMenu: some View {
        Menu {
            ForEach(tokens, id: \.name) { token in
                Button {
                    typed = (current?.template ?? "") + "{\(token.name)}"
                    editingTemplate = true
                } label: {
                    Text(token.name.replacingOccurrences(of: "_", with: " "))
                    Text(token.description)
                }
            }
        } label: {
            SettingsLabel(title: "Add a field", systemImage: "plus.circle", tint: .brand)
        }
    }

    @ViewBuilder
    private var preview: some View {
        if let examples {
            VStack(alignment: .leading, spacing: Spacing.s) {
                ForEach(examples, id: \.self) { example in
                    let parts = example.path.split(separator: "/").map(String.init)
                    VStack(alignment: .leading, spacing: Spacing.hair) {
                        ForEach(Array(parts.enumerated()), id: \.offset) { index, part in
                            HStack(spacing: Spacing.xs) {
                                Image(systemName: index == parts.count - 1 ? "music.note" : "folder")
                                    .font(.glyph(.caption))
                                    .foregroundStyle(index == parts.count - 1 ? Color.inkSecondary : .inkTertiary)
                                Text(part)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                    .foregroundStyle(index == parts.count - 1 ? Color.ink : .inkSecondary)
                            }
                            .padding(.leading, CGFloat(index) * 14)
                        }
                    }
                }
            }
            .font(.plex(.footnote))
            .opacity(invalid ? 0.4 : 1)
            .padding(.vertical, Spacing.xs)
        } else {
            LoadingState()
        }
    }

    private func choice<T: Equatable>(
        _ title: String, value: String, options: [(String, T)], set: @escaping (T) -> Void
    ) -> some View {
        Menu {
            ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                Button(option.0) { set(option.1) }
            }
        } label: {
            HStack {
                Text(title).font(.plex(.rowTitle)).foregroundStyle(.ink)
                Spacer(minLength: Spacing.m)
                Text(value).font(.plex(.detail)).foregroundStyle(.inkSecondary).lineLimit(1)
                Image(systemName: "chevron.up.chevron.down").font(.glyph(.caption, weight: .semibold)).foregroundStyle(.inkTertiary)
            }
            .padding(.vertical, Spacing.s)
            .contentShape(Rectangle())
        }
        .flatListRow()
    }

    private func discLabel(_ value: String) -> String {
        ["disc-prefix": "2-03", "continuous": "15", "per-disc": "03"][value] ?? value
    }

    private func spaceLabel(_ value: String) -> String {
        ["preserve": "Keep", "collapse": "Tidy", "underscore": "Use _"][value] ?? value
    }

    // MARK: Changes

    /// A choice: saved at once, with the template as it last saved.
    private func edit<T>(_ key: WritableKeyPath<NamingSettings, T>, _ value: T) {
        guard var next = saved else { return }
        next[keyPath: key] = value
        Haptics.selection()
        persist(next)
    }

    /// Return finishes the template (it's one line that wraps).
    private func typeTemplate(_ text: String) {
        if text.contains("\n") {
            typed = text.replacingOccurrences(of: "\n", with: "")
            editingTemplate = false
        } else {
            typed = text
        }
    }

    /// The template saves when it reads; one that doesn't stays as typed with its error under it.
    private func commitTemplate() {
        guard let typed, var next = saved, !invalid else { return }
        if typed == next.template { self.typed = nil; return }
        next.template = typed
        persist(next)
    }

    /// Shows the change at once; a refusal puts the old value back and says why, with Try again.
    private func persist(_ next: NamingSettings) {
        let before = saved
        saved = next
        refused = nil
        saving = true
        Task {
            defer { saving = false }
            do {
                saved = try await app.api { try await $0.saveNaming(next) }
                if typed == next.template { typed = nil }
                savedAt = .now
                await app.downloads.refresh()
            } catch {
                Haptics.error()
                saved = before
                refused = (APIError.message(error), next)
            }
        }
    }

    private func load() async {
        do {
            saved = try await app.api { try await $0.naming() }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
        if tokens.isEmpty, let list = try? await app.api({ try await $0.namingTokens() }) { tokens = list }
    }

    private func refreshPreview() async {
        guard let settings = current else { return }
        // Typing: wait for a pause before asking.
        try? await Task.sleep(for: .milliseconds(300))
        if Task.isCancelled { return }
        do {
            if let found = try await app.api({ try await $0.namingPreview(settings) }) {
                withAnimation(.smooth) { examples = found; invalid = false }
            } else {
                invalid = true
            }
        } catch {
            if !APIError.from(error).isCancelled { self.error = APIError.message(error) }
        }
    }

    /// Applies the layout your library already uses and saves it, with Undo (web: the same toast).
    private func detect() {
        detecting = true
        Task {
            defer { detecting = false }
            do {
                let layout = try await app.api { try await $0.detectNaming() }
                guard let before = saved else { return }
                detected = layout
                typed = nil
                persist(NamingSettings(template: layout.template, options: layout.options))
                Toasts.shared.show("Matches \(layout.matching) of \(layout.sampled)", action: (title: "Undo", run: {
                    detected = nil
                    persist(before)
                }))
            } catch {
                Toasts.shared.error(APIError.message(error))
            }
        }
    }
}
