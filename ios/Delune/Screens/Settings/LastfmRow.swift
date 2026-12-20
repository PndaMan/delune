import SafariServices
import SwiftUI

// MARK: - Last.fm

/// Last.fm on one row: Connect opens last.fm to approve delune; linked shows the account and Disconnect.
/// Shown only when the server has a Last.fm key: `account.enabled`.
struct LastfmRow: View {
    @Environment(AppModel.self) private var app
    @Binding var account: LastfmAccount?
    @State private var approving: LastfmConnect?
    /// The state of the last Connect, until it's finished.
    @State private var asked: String?
    @State private var problem: String?
    @State private var busy = false

    var body: some View {
        row
            .sheet(item: $approving, onDismiss: finishOnClose) { connect in
                SafariSheet(url: connect.url)
                    .ignoresSafeArea()
                    .task { await waitForApproval(connect.state) }
            }
    }

    private var row: some View {
        HStack(spacing: 14) {
            Text("fm")
                .font(.plex(size: 12, weight: .semibold, relativeTo: .caption))
                .foregroundStyle(.white)
                .frame(width: 30, height: 30)
                .background(Color(red: 0.84, green: 0.06, blue: 0.03), in: Circle())
            VStack(alignment: .leading, spacing: 2) {
                Text("Last.fm").font(.plex(.rowTitle)).foregroundStyle(.ink)
                if let name = account?.username {
                    Text(name).font(.plex(.footnote)).foregroundStyle(.inkSecondary)
                } else if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger)
                }
            }
            Spacer()
            if account?.username != nil {
                Button("Disconnect") { Task { await disconnect() } }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glass)
                    .controlSize(.small)
                    .disabled(busy)
            } else {
                Button("Connect") { Task { await connect() } }
                    .font(.plex(.bodyMedium))
                    .buttonStyle(.glassProminent)
                    .controlSize(.small)
                    .disabled(busy)
            }
        }
        .padding(.vertical, 8)
    }

    private func connect() async {
        busy = true
        defer { busy = false }
        do {
            let connect = try await app.api { try await $0.connectLastfm() }
            asked = connect.state
            approving = connect
            problem = nil
        } catch {
            problem = APIError.message(error)
            Haptics.error()
        }
    }

    /// Closed by hand: approval may have just happened, so ask once more.
    private func finishOnClose() {
        guard let state = asked, account?.username == nil else { return }
        asked = nil
        Task {
            if let linked = try? await app.api({ try await $0.finishLastfm(state) }), linked.username != nil {
                account = linked
            }
        }
    }

    /// Ask the server every couple of seconds while last.fm is open; close it once approved.
    private func waitForApproval(_ state: String) async {
        while !Task.isCancelled {
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            do {
                let linked = try await app.api { try await $0.finishLastfm(state) }
                if linked.username != nil {
                    account = linked
                    asked = nil
                    approving = nil
                    Haptics.success()
                    return
                }
            } catch {
                problem = APIError.message(error)
                asked = nil
                approving = nil
                return
            }
        }
    }

    private func disconnect() async {
        busy = true
        defer { busy = false }
        account = (try? await app.api { try await $0.disconnectLastfm() }) ?? account
    }
}

extension LastfmConnect: Identifiable {
    var id: String { state }
}

/// last.fm's approval page, in the app.
private struct SafariSheet: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> SFSafariViewController { SFSafariViewController(url: url) }

    func updateUIViewController(_ controller: SFSafariViewController, context: Context) {}
}
