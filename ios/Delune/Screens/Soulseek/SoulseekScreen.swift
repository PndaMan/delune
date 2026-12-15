import SwiftUI

/// The Soulseek tab, for admins (placeholder for spec C8-C15): the connection, conversations,
/// favourite people and uploads.
struct SoulseekScreen: View {
    @Environment(AppModel.self) private var app
    @State private var chat: ChatOverview?
    @State private var favourites: [FavouriteUser] = []
    @State private var uploads: [SoulseekUpload] = []
    @State private var failed: (any Error)?

    var body: some View {
        NavigationStack {
            List {
                PageTitle("Soulseek")
                    .flatListRow()
                    .listRowSeparator(.hidden)
                if let status = app.soulseek {
                    FlatRow(status.username ?? "Soulseek", detail: status.summary) {
                        MoonView(illumination: status.state == .online ? 1 : 0.35, size: 40)
                    }
                    .flatListRow()
                }
                if let failed, chat == nil {
                    ErrorState(failed) { Task { await load() } }
                        .flatListRow()
                        .listRowSeparator(.hidden)
                } else if chat == nil {
                    LoadingState().flatListRow().listRowSeparator(.hidden)
                }
                if let chat, !chat.conversations.isEmpty {
                    Section {
                        ForEach(chat.conversations) { conversation in
                            FlatRow(
                                conversation.username,
                                detail: conversation.last?.text,
                                emphasised: conversation.unread > 0
                            ) {
                                AvatarView(username: conversation.username, size: 44)
                            } trailing: {
                                VStack(alignment: .trailing, spacing: 6) {
                                    if let last = conversation.last {
                                        Text(Format.relative(last.at)).font(.plex(.footnote)).foregroundStyle(.inkTertiary)
                                    }
                                    if conversation.unread > 0 { UnreadDot() }
                                }
                            }
                            .flatListRow()
                        }
                    } header: {
                        SectionHeader("Messages")
                    }
                }
                if !favourites.isEmpty {
                    Section {
                        ForEach(favourites) { person in
                            FlatRow(person.username, detail: "\(person.folders.formatted()) folders") {
                                AvatarView(username: person.username, size: 44)
                            }
                            .flatListRow()
                        }
                    } header: {
                        SectionHeader("Favourites")
                    }
                }
                if !uploads.isEmpty {
                    Section {
                        ForEach(uploads) { upload in
                            FlatRow(
                                Format.trackTitle((upload.filename.replacingOccurrences(of: "\\", with: "/") as NSString).lastPathComponent),
                                detail: upload.username
                            ) {
                                CoverArt(nil, size: CoverSize.small, progress: upload.size > 0 ? Double(upload.bytes) / Double(upload.size) : nil)
                            } trailing: {
                                if upload.speed > 0 {
                                    Text(Format.speed(upload.speed)).font(.plex(.footnote)).monospacedDigit().foregroundStyle(.inkSecondary)
                                }
                            }
                            .flatListRow()
                        }
                    } header: {
                        SectionHeader("Uploads")
                    }
                }
            }
            .listStyle(.plain)
            .listSectionSeparator(.hidden)
            .nightSky()
            .refreshable { await load() }
            .deluneTopBar("Soulseek")
        }
        .task { await load() }
    }

    private func load() async {
        await app.refreshSoulseek()
        do {
            chat = try await app.api { try await $0.chat() }
            favourites = (try? await app.api { try await $0.favourites() }) ?? []
            uploads = (try? await app.api { try await $0.uploads() }) ?? []
            failed = nil
        } catch {
            failed = error
        }
    }
}

#Preview {
    SoulseekScreen()
        .environment(AppModel.shared)
        .environment(Router.shared)
}
