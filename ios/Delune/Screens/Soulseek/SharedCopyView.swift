import SwiftUI

/// A shared album opened from a link (`/soulseek/users/<user>?copy=<folder>`): loads the folder,
/// then shows it as the copy page, the same one a tap on the folder in their shares opens.
struct SharedCopyView: View {
    let username: String
    let folder: String
    var zoom: Namespace.ID

    @Environment(AppModel.self) private var app
    @State private var candidate: Candidate?
    @State private var failed: String?

    var body: some View {
        Group {
            if let candidate {
                ReleaseView(candidate: candidate, context: SoulseekPath.context(folder))
                    .zoomDestination(id: candidate.id, in: zoom)
            } else if let failed {
                ErrorState(failed) { Task { await load() } }
                    .frame(maxHeight: .infinity)
                    .nightSky()
            } else {
                LoadingState(.header)
                    .frame(maxHeight: .infinity, alignment: .top)
                    .nightSky()
            }
        }
        .task { if candidate == nil { await load() } }
    }

    private func load() async {
        let (username, folder) = (username, folder)
        failed = nil
        do {
            var loaded = try await app.api { try await $0.folder(of: username, path: folder) }
            // Same id as the folder row's zoom source in their shares.
            loaded.id = "\(username)\u{1F}\(folder)"
            candidate = loaded
        } catch {
            failed = APIError.message(error)
        }
    }
}
