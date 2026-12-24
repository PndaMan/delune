import SwiftUI

/// Report a problem: one optional line of what went wrong. What the app saw just before goes with it
/// (Reports/). A page rather than a sheet, like everything that opens from Profile.
struct ReportProblemPage: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var working = false
    @FocusState private var focused: Bool

    static let limit = 2000

    /// The server last known to keep reports, so Profile asks it once, and the button is still there when it
    /// can't be reached.
    private static var known: String? {
        get { UserDefaults.standard.string(forKey: "reports.server") }
        set { UserDefaults.standard.set(newValue, forKey: "reports.server") }
    }

    /// Whether the paired server keeps reports. While it can't be reached: only if it's known to.
    static func available(on app: AppModel) async -> Bool {
        guard let client = app.client else { return false }
        if known == client.base.absoluteString { return true }
        guard await client.keepsReports() == true else { return false }
        known = client.base.absoluteString
        return true
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.m) {
            PageTitle("Report a problem").padding(.horizontal, Spacing.page)
            TextField("What went wrong?", text: $text, axis: .vertical)
                .font(.plex(.body))
                .foregroundStyle(.ink)
                .lineLimit(3...8)
                .focused($focused)
                .padding(.horizontal, Spacing.page)
                .onChange(of: text) { _, next in
                    if next.count > Self.limit { text = String(next.prefix(Self.limit)) }
                }
            StickyActionButton(title: "Send", isWorking: working) {
                Task { await send() }
            }
            .padding(.horizontal, Spacing.page)
            if app.me?.admin != true {
                Text("Whoever runs your server can read it.")
                    .font(.plex(.footnote))
                    .foregroundStyle(.inkSecondary)
                    .padding(.horizontal, Spacing.page)
            }
            Spacer(minLength: 0)
        }
        .nightSky()
        .detailPage("Report a problem")
        .onAppear { focused = true }
    }

    private func send() async {
        working = true
        defer { working = false }
        do {
            let sent = try await Reports.shared.send(note: text)
            Toasts.shared.show(sent == .now ? "Sent" : "Sends when you're back online")
            dismiss()
        } catch {
            Toasts.shared.error(APIError.message(error))
        }
    }
}

#Preview {
    NavigationStack { ReportProblemPage() }
        .environment(AppModel.shared)
}
