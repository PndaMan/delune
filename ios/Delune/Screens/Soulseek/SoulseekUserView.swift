import SwiftUI

/// A Soulseek person: who they are, and everything they share as a folder tree. Album folders
/// open as a copy that can be downloaded.
struct SoulseekUserView: View {
    let username: String
    var zoom: Namespace.ID

    @Environment(AppModel.self) private var app
    @Environment(SoulseekModel.self) private var model
    @State private var user: SoulseekUser?
    @State private var userError: String?
    @State private var tree: ShareTree?
    @State private var nodes: [ShareNode] = []
    @State private var treeError: String?
    @State private var loadingTree = false
    @State private var open: Set<String> = []
    @State private var filter = ""
    @State private var opening: String?
    @State private var openError: String?
    /// What the library holds of each album folder, by path.
    @State private var holdings: [String: LibraryHolding] = [:]

    private var rows: [ShareNode] { ShareTreeIndex.visibleRows(nodes, open: open, filter: filter) }

    var body: some View {
        List {
            header
                .listRowSeparator(.hidden)
                .flatListRow()
            content
        }
        .listStyle(.plain)
        .nightSky()
        .navigationTitle(username)
        .navigationBarTitleDisplayMode(.inline)
        .modifier(FolderFilter(active: !(tree?.folders.isEmpty ?? true), text: $filter, count: tree?.folders.count ?? 0))
        .refreshable { await load(force: true) }
        .task { await load(force: false) }
    }

    // MARK: Header

    private var header: some View {
        VStack(alignment: .leading, spacing: 0) {
            PeerAvatar(
                username: username, size: 96, cornerRadius: 26, picture: user?.profile?.hasPicture ?? false,
                presence: user?.exists == true ? user?.presence : nil)
            HStack(alignment: .center, spacing: Spacing.s) {
                Text(username)
                    .plexStyle(.display)
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                if user?.exists == true {
                    FavouriteStar(username: username, on: model.isFavourite(username)) {
                        let on = !model.isFavourite(username)
                        Task { await model.setFavourite(username, on) }
                    }
                }
            }
            .padding(.top, Spacing.l)
            if let user, user.exists {
                Text(statusLine(user))
                    .font(.plex(.rowTitle))
                    .foregroundStyle(Color.ink.opacity(0.85))
                    .padding(.top, 2)
                facts(user)
                    .padding(.top, Spacing.s)
                if let description = user.profile?.description.trimmingCharacters(in: .whitespacesAndNewlines),
                   !description.isEmpty
                {
                    Text(description)
                        .font(.plex(.body))
                        .foregroundStyle(.inkSecondary)
                        .lineSpacing(3)
                        .padding(.top, Spacing.m)
                }
                Button {
                    model.open(.conversation(username))
                } label: {
                    Label("Message", systemImage: "bubble.left.fill")
                        .font(.plex(.bodyMedium))
                        .padding(.horizontal, Spacing.xxs)
                }
                .buttonStyle(.glass)
                .controlSize(.large)
                .padding(.top, Spacing.l)
            } else if let userError {
                Text(userError)
                    .font(.plex(.body))
                    .foregroundStyle(.danger)
                    .padding(.top, Spacing.xs)
            } else if user == nil {
                HStack(spacing: Spacing.xs) {
                    ProgressView().controlSize(.small)
                    Text("Asking the Soulseek server")
                }
                .font(.plex(.detail))
                .foregroundStyle(.inkSecondary)
                .padding(.top, Spacing.xs)
            }
        }
        .padding(.top, Spacing.m)
        .padding(.bottom, Spacing.l)
    }

    private func statusLine(_ user: SoulseekUser) -> String {
        guard let code = user.country, let country = Locale.current.localizedString(forRegionCode: code) else {
            return user.presence.label
        }
        return "\(user.presence.label) in \(country)"
    }

    private func facts(_ user: SoulseekUser) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text("\(user.files.formatted()) files in \(user.folders.formatted()) folders")
                .foregroundStyle(.inkSecondary)
            HStack(spacing: 0) {
                if user.avgSpeed > 0 {
                    Text(Format.speed(user.avgSpeed)).foregroundStyle(.inkSecondary)
                    Text(", ").foregroundStyle(.inkSecondary)
                }
                if let profile = user.profile {
                    if profile.slotsFree {
                        Text(user.avgSpeed > 0 ? "free slot now" : "Free slot now").foregroundStyle(.qualityLossless)
                    } else {
                        Text(Format.plural(profile.queueSize, "person", "people") + " waiting").foregroundStyle(.qualityHiRes)
                    }
                }
            }
        }
        .font(.plex(.detail))
        .monospacedDigit()
    }

    // MARK: Body

    @ViewBuilder
    private var content: some View {
        if let user, !user.exists {
            EmptyState("There's nobody called \(username)", illumination: 0)
                .listRowSeparator(.hidden).flatListRow()
        } else if let user, user.presence == .offline, tree == nil {
            EmptyState("\(username) is offline", illumination: 0.05)
                .listRowSeparator(.hidden).flatListRow()
        } else if let treeError, tree == nil {
            ErrorState(treeError) { Task { await loadTree() } }
                .listRowSeparator(.hidden).flatListRow()
        } else if let tree {
            if tree.folders.isEmpty {
                EmptyState("\(username) isn't sharing anything", illumination: 0.1)
                    .listRowSeparator(.hidden).flatListRow()
                if tree.privateFolders > 0 {
                    privateNote(tree.privateFolders).flatListRow()
                }
            } else {
                Section {
                    if let openError {
                        Text(openError)
                            .font(.plex(.detail))
                            .foregroundStyle(.danger)
                            .listRowSeparator(.hidden)
                            .flatListRow()
                    }
                    let rows = rows
                    if rows.isEmpty {
                        Text("No folders match “\(filter)”")
                            .font(.plex(.body))
                            .foregroundStyle(.inkSecondary)
                            .padding(.vertical, Spacing.xl)
                            .listRowSeparator(.hidden)
                            .flatListRow()
                    }
                    ForEach(rows) { node in
                        if node.isAlbum {
                            albumRow(node)
                        } else {
                            folderRow(node)
                        }
                    }
                } header: {
                    sharesHeader(tree)
                }
            }
        } else if user?.exists == true {
            HStack(spacing: Spacing.s) {
                ProgressView()
                Text("Fetching everything \(username) shares")
                    .font(.plex(.body))
                    .foregroundStyle(.inkSecondary)
            }
            .padding(.vertical, Spacing.xl)
            .listRowSeparator(.hidden)
            .flatListRow()
        }
    }

    private func sharesHeader(_ tree: ShareTree) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline) {
                Text("Shares").plexStyle(.section).foregroundStyle(.ink)
                Spacer()
                if tree.privateFolders > 0 {
                    privateNote(tree.privateFolders)
                }
            }
            if let saved = tree.savedAt, loadingTree {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.mini)
                    Text("Saved \(Format.ago(saved)), checking for anything new")
                }
                .font(.plex(.footnote))
                .foregroundStyle(.inkSecondary)
            }
        }
        .textCase(nil)
        .padding(.horizontal, Spacing.page)
        .padding(.top, Spacing.s)
        .padding(.bottom, Spacing.xs)
        .listRowInsets(EdgeInsets())
    }

    private func privateNote(_ count: Int) -> some View {
        Label(Format.plural(count, "private folder") + " hidden", systemImage: "lock")
            .font(.plex(.footnote))
            .foregroundStyle(.inkSecondary)
            .labelStyle(.titleAndIcon)
    }

    private func folderRow(_ node: ShareNode) -> some View {
        let expanded = open.contains(node.path) || !filter.isEmpty
        return Button {
            guard node.isExpandable, filter.isEmpty else { return }
            withAnimation(.smooth(duration: 0.25)) {
                if open.contains(node.path) { open.remove(node.path) } else { open.insert(node.path) }
            }
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "chevron.right")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.inkTertiary)
                    .rotationEffect(.degrees(expanded ? 90 : 0))
                    .opacity(node.isExpandable ? 1 : 0)
                    .frame(width: 14)
                Image(systemName: expanded ? "folder.fill" : "folder")
                    .font(.system(size: 15))
                    .foregroundStyle(.inkSecondary)
                    .frame(width: 20)
                Text(SoulseekPath.displayName(node.name))
                    .font(.plex(.body))
                    .foregroundStyle(Color.ink.opacity(0.85))
                    .lineLimit(1)
                Spacer(minLength: Spacing.xs)
                if node.isExpandable {
                    Text(Format.plural(node.count, "album"))
                        .font(.plex(.footnote))
                        .monospacedDigit()
                        .foregroundStyle(.inkTertiary)
                }
            }
            .padding(.leading, indent(node))
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .listRowSeparator(.hidden)
        .flatListRow()
        .accessibilityAddTraits(node.isExpandable ? .isButton : [])
        .accessibilityValue(node.isExpandable ? (expanded ? "Open" : "Closed") : "")
    }

    private func albumRow(_ node: ShareNode) -> some View {
        let folder = node.folder!
        let name = SoulseekPath.album(ofFolder: node.path)
        let title = name.disc.map { "\(name.album), \($0)" } ?? name.album
        let job = app.downloads.jobs.first { $0.username == username && $0.folder == node.path && $0.status != .cancelled }
        let tier = QualityTier(label: folder.qualityLabel)
        let state = folderState(job: job, holding: holdings[node.path], audioFiles: folder.audioFiles)
        return Button {
            Task { await openFolder(node) }
        } label: {
            HStack(spacing: Spacing.s) {
                CoverArt.folder(
                    artist: name.artist, album: name.album, context: SoulseekPath.context(node.path), size: CoverSize.small,
                    state: state)
                    .overlay {
                        if opening == node.path {
                            ZStack {
                                RoundedRectangle(cornerRadius: Radius.lg, style: .continuous).fill(Color.ground.opacity(0.6))
                                ProgressView().tint(.brand)
                            }
                        }
                    }
                    .zoomSource(id: "\(username)\u{1F}\(node.path)", in: zoom)
                VStack(alignment: .leading, spacing: 3) {
                    Text(title)
                        .font(.plex(.rowTitle))
                        .foregroundStyle(.ink)
                        .lineLimit(1)
                    if let artist = name.artist {
                        Text(artist)
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: Spacing.xs)
                VStack(alignment: .trailing, spacing: 3) {
                    QualityMark(label: folder.qualityLabel ?? "Unknown", tier: tier)
                    if state == .inLibrary {
                        Text("In library").foregroundStyle(.qualityLossless)
                    } else if job?.isRunning == true {
                        Text("Downloading").foregroundStyle(.brand)
                    } else {
                        Text(Format.plural(folder.audioFiles, "track")).foregroundStyle(.inkSecondary)
                    }
                }
                .font(.plex(.footnote))
                .monospacedDigit()
            }
            .padding(.leading, indent(node))
            .padding(.vertical, 6)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(opening != nil)
        .listRowSeparator(.hidden)
        .flatListRow()
        .task(id: node.path) {
            guard holdings[node.path] == nil else { return }
            let found = await app.holding(artist: name.artist, album: name.album, context: SoulseekPath.context(node.path))
            if let found { withAnimation(.smooth) { holdings[node.path] = found } }
        }
    }

    /// Its download first, then what the library holds: every track, or some.
    private func folderState(job: DownloadJob?, holding: LibraryHolding?, audioFiles: Int) -> CoverState? {
        if let job, job.isRunning { return .downloading(job.progress) }
        if job?.importedTo != nil { return .inLibrary }
        guard let holding, holding.owned else { return nil }
        return holding.tracks.count >= audioFiles ? .inLibrary : .partial
    }

    private func indent(_ node: ShareNode) -> CGFloat { CGFloat(min(node.depth, 8)) * 12 }

    // MARK: Loading

    private func load(force: Bool) async {
        let username = username
        do {
            let found = try await app.api { try await $0.soulseekUser(username) }
            withAnimation(.smooth) { user = found }
            userError = nil
            if found.exists { model.remember(username) }
            if found.exists, found.presence != .offline || force { await loadTree() }
        } catch {
            userError = APIError.message(error)
            // A favourite's saved shares can still show.
            await loadTree()
        }
    }

    private func loadTree() async {
        let username = username
        loadingTree = true
        treeError = nil
        defer { loadingTree = false }
        do {
            let fresh = try await app.api { try await $0.shares(of: username) }
            let built = ShareTreeIndex.build(fresh.folders)
            if tree == nil { open = ShareTreeIndex.initiallyOpen(built) }
            withAnimation(.smooth) {
                tree = fresh
                nodes = built
            }
        } catch {
            if tree == nil { treeError = APIError.message(error) }
        }
    }

    private func openFolder(_ node: ShareNode) async {
        let (username, path) = (username, node.path)
        opening = path
        openError = nil
        defer { opening = nil }
        do {
            var candidate = try await app.api { try await $0.folder(of: username, path: path) }
            // Same id as the cover's zoom source, so the art grows into the copy.
            candidate.id = "\(username)\u{1F}\(path)"
            Haptics.light()
            model.open(.release(candidate, context: SoulseekPath.context(path)))
        } catch {
            openError = APIError.message(error)
            Haptics.error()
        }
    }
}

/// The share filter in the navigation bar, once there's something to filter.
private struct FolderFilter: ViewModifier {
    var active: Bool
    @Binding var text: String
    var count: Int

    func body(content: Content) -> some View {
        if active {
            content.searchable(
                text: $text, placement: .navigationBarDrawer(displayMode: .automatic),
                prompt: "Filter \(count.formatted()) folders")
        } else {
            content
        }
    }
}
