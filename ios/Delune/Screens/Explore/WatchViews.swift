import SwiftUI

// What delune watches for you: Out now and concerts in Explore, concerts on artist pages, your
// concert city in Profile, and upgrades for admins.

// MARK: - Explore rows

/// New releases, one row (Apple Music's one New Releases shelf): Explore's out-now picks, then the
/// followed artists' releases it didn't have, upcoming last. Out now gets Get best copy, upcoming
/// "Get it when it's out"; See all is the Radar. A failed radar keeps what showed, with Try again.
struct NewReleasesSection: View {
    let picks: [Pick]

    @Environment(AppModel.self) private var app
    @State private var navigation = ExploreNavigation.shared
    @State private var radar: [RadarRelease] = []
    @State private var failure: APIError?

    private var canSearch: Bool { app.permissions?.search ?? true }

    var body: some View {
        let items = ExploreModel.newReleases(picks: picks, radar: radar)
        // A stack, not a Group: the task must run while it's still empty.
        VStack(alignment: .leading, spacing: 0) {
            if !items.isEmpty || failure != nil {
                if canSearch {
                    SectionHeader("New releases") { navigation.path.append(SearchRoute.radar) }
                        .padding(.horizontal, Spacing.page)
                } else {
                    SectionHeader("New releases").padding(.horizontal, Spacing.page)
                }
            }
            if !items.isEmpty {
                Shelf {
                    ForEach(items) { item in
                        switch item {
                        case .pick(let pick): PickCard(pick: pick, width: 150)
                        case .radar(let release): RadarCard(release: release, width: 150)
                        }
                    }
                }
            }
            if let failure {
                ReasonLine(error: failure, retry: retry)
                    .padding(.horizontal, Spacing.page)
                    .padding(.bottom, Spacing.s)
            }
        }
        .task { await load() }
        // Follows change the radar; an import takes a release off it.
        .onTopic(["follows", "downloads"]) { await load() }
    }

    /// Try again, only when asking again could help. (A computed closure: a ternary inside the
    /// view builder trips the type checker.)
    private var retry: (() -> Void)? {
        guard let failure, failure.isTransient else { return nil }
        return { Task { await load() } }
    }

    private func load() async {
        guard canSearch else { return }
        do {
            let fresh = try await app.api { try await $0.radar() }
            withAnimation(.smooth) {
                radar = fresh
                failure = nil
            }
        } catch {
            let failed = APIError.from(error)
            if failed.isCancelled { return }
            // An older server without the radar: the picks alone, no complaint.
            if case .server(404, _, _) = failed { return }
            withAnimation(.smooth) { failure = failed }
        }
    }
}

/// Concerts near your city by artists you play. Each card opens the artist.
struct ConcertsSection: View {
    let city: String
    let concerts: [Concert]

    var body: some View {
        SectionHeader("Concerts near \(city)").padding(.horizontal, Spacing.page)
        Shelf {
            ForEach(concerts) { concert in
                ConcertCard(concert: concert)
            }
        }
    }
}

/// The artist's photo, then the date, the artist and the venue.
private struct ConcertCard: View {
    let concert: Concert
    @Environment(AppModel.self) private var app
    @State private var picture: String?

    var body: some View {
        NavigationLink(value: SearchRoute.artist(concert.artist)) {
            VStack(alignment: .leading, spacing: 0) {
                RemoteImage(address: picture, maxPixels: 800, cornerRadius: Radius.xl)
                    .frame(width: 250, height: 166)
                    .clipShape(RoundedRectangle(cornerRadius: Radius.xl, style: .continuous))
                    .shadow(color: .black.opacity(0.35), radius: 14, y: 8)
                Text(concert.when)
                    .font(.plex(.footnote, weight: .semibold))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                    .padding(.top, Spacing.xs)
                Text(concert.artist)
                    .font(.plex(.body, weight: .medium))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .padding(.top, Spacing.hair)
                if let venue = concert.venue {
                    Text(venue)
                        .font(.plex(.footnote, weight: .regular))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                        .padding(.top, Spacing.hair)
                }
            }
            .frame(width: 250, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(concert.artist), \(concert.when)\(concert.venue.map { ", \($0)" } ?? "")")
        .task {
            let name = concert.artist
            picture = try? await app.api { try await $0.artist(name) }.picture
        }
    }
}

// MARK: - Artist page

/// An artist's concerts near your city, each with Tickets. Shows nothing without a city or concerts.
struct ArtistConcerts: View {
    let artist: String
    @Environment(AppModel.self) private var app
    @State private var found: Concerts?

    var body: some View {
        // A stack, not a Group: an empty Group drops its .task, so nothing would load.
        VStack(alignment: .leading, spacing: 0) {
            if let found, let city = found.city, !found.concerts.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    SectionHeader("Concerts near \(city)")
                    ForEach(found.concerts.prefix(6)) { concert in
                        ConcertRow(concert: concert)
                        if concert.id != found.concerts.prefix(6).last?.id { Divider().overlay(Color.hairline) }
                    }
                }
                .padding(.horizontal, Spacing.page)
            }
        }
        .task {
            let artist = artist
            found = try? await app.api { try await $0.concerts(artist: artist) }
        }
    }
}

/// The day, the venue and time, and Tickets.
private struct ConcertRow: View {
    let concert: Concert

    var body: some View {
        HStack(spacing: Spacing.m) {
            VStack(spacing: Spacing.hair) {
                Text(concert.dayNumber)
                    .font(.plex(.section, weight: .semibold))
                    .foregroundStyle(.ink)
                    .monospacedDigit()
                Text(concert.month)
                    .font(.plex(.caption, weight: .medium))
                    .foregroundStyle(.inkSecondary)
            }
            .frame(width: 44)
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(concert.venue ?? concert.artist)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(concert.when)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: Spacing.xs)
            if let url = concert.ticketsURL {
                Link(destination: url) {
                    Label("Tickets", systemImage: "ticket")
                        .font(.plex(.detail, weight: .semibold))
                }
                .buttonStyle(.glass)
                .fixedSize()
            }
        }
        .padding(.vertical, Spacing.s)
    }
}

// MARK: - Profile: your concert city

/// Concert alerts: on for a city you type, off with one tap. Only shows when the server can look
/// concerts up.
struct ConcertSettings: View {
    @Environment(AppModel.self) private var app
    @State private var concerts: Concerts?
    @State private var typed = ""
    @State private var saving = false
    @State private var error: String?
    @FocusState private var typing: Bool

    var body: some View {
        SettingsPage("Concerts") {
            SettingsLoad(value: concerts, error: error, retry: { Task { await load() } }) { concerts in
                if let city = concerts.city {
                    SettingsValue(title: "City", value: city).flatListRow()
                    // A flat red row, as in Settings: turning off isn't the page's main action.
                    Button(role: .destructive) {
                        Task { await save(nil) }
                    } label: {
                        Text("Turn off")
                            .font(.plex(.rowTitle))
                            .foregroundStyle(.danger)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, Spacing.s)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(saving)
                    .flatListRow()
                } else {
                    TextField("Your city", text: $typed)
                        .font(.plex(.rowTitle))
                        .textContentType(.addressCity)
                        .submitLabel(.done)
                        .focused($typing)
                        .onSubmit { Task { await save(typed) } }
                        .padding(.vertical, Spacing.s)
                        .flatListRow()
                    Button {
                        Task { await save(typed) }
                    } label: {
                        HStack(spacing: Spacing.xs) {
                            if saving { InlineSpinner(.small, tint: .onBrand) }
                            Text("Turn on")
                        }
                        .font(.plex(.rowTitle, weight: .semibold))
                        .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.glassProminent)
                    .controlSize(.large)
                    .disabled(saving || typed.trimmingCharacters(in: .whitespaces).isEmpty)
                    .padding(.top, Spacing.m)
                    .titleRow()
                }
                if let problem = self.problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
            }
        }
        .task { await load() }
    }

    @State private var problem: String?

    private func load() async {
        do {
            concerts = try await app.api { try await $0.concerts() }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    private func save(_ city: String?) async {
        saving = true
        problem = nil
        defer { saving = false }
        do {
            let city = city?.trimmingCharacters(in: .whitespaces)
            concerts = try await app.api { try await $0.setConcertCity(city) }
            typed = ""
            typing = false
            Haptics.success()
            Task { await ExploreModel.shared.refresh() }
        } catch {
            problem = APIError.message(error)
            Haptics.error()
        }
    }
}

// MARK: - Profile: upgrades (admins)

/// Library albums a FLAC copy could replace. Upgrade hunts one; Upgrade all the next twenty. The
/// old copy goes only once the new one is imported from Ready to check.
struct UpgradesView: View {
    @Environment(AppModel.self) private var app
    @State private var upgrades: Upgrades?
    @State private var error: String?
    @State private var filter = Filter.all
    /// A row's hunt, in the one hunt sheet over this page (Upgrades is a page in Downloads).
    @State private var openHunt: Hunt?

    enum Filter: String, CaseIterable, Identifiable {
        case all = "All", lossy = "Lossy", cd = "16-bit"
        var id: String { rawValue }
    }

    private var shown: [UpgradeAlbum] {
        (upgrades?.albums ?? []).filter { filter == .all || (filter == .lossy) == $0.lossy }
    }

    private var mixed: Bool {
        let albums = upgrades?.albums ?? []
        return albums.contains { $0.lossy } && albums.contains { !$0.lossy }
    }

    var body: some View {
        SettingsPage("Upgrades") {
            SettingsLoad(value: upgrades, error: error, retry: { Task { await load() } }) { upgrades in
                if upgrades.albums.isEmpty {
                    EmptyState(upgrades.checkedAt == nil ? "Looking through the library" : "Nothing to upgrade",
                               illumination: 0.3)
                        .frame(maxWidth: .infinity)
                        .titleRow()
                    if let progress = upgrades.progress { checked(progress).frame(maxWidth: .infinity).titleRow() }
                } else {
                    if mixed {
                        Picker("Show", selection: $filter) {
                            ForEach(Filter.allCases) { Text($0.rawValue).tag($0) }
                        }
                        .pickerStyle(.segmented)
                        .titleRow()
                    }
                    HStack {
                        VStack(alignment: .leading, spacing: Spacing.hair) {
                            Text(shown.count == 1 ? "1 album" : "\(shown.count) albums")
                                .font(.plex(.rowTitle))
                                .foregroundStyle(.inkSecondary)
                            if let progress = upgrades.progress { checked(progress) }
                        }
                        Spacer()
                        if app.canHunt {
                            Button(action: upgradeAll) {
                                HStack(spacing: Spacing.xs) {
                                    if startingAll {
                                        StartingMark(size: 13)
                                    } else {
                                        Image(systemName: "arrow.up").font(.glyph(.footnote, weight: .bold))
                                    }
                                    Text("Upgrade all")
                                }
                                .font(.plex(.body, weight: .semibold))
                            }
                            .buttonStyle(.glassProminent)
                            .disabled(startingAll)
                        }
                    }
                    .padding(.top, Spacing.s)
                    .titleRow()
                    if let reason = Starts.shared.reason(HuntsModel.upgradeAllID) {
                        ReasonLine(reason: reason, retry: retryUpgradeAll).titleRow()
                    }
                    ForEach(shown) { album in
                        row(album).flatListRow()
                    }
                }
            }
        }
        .animation(.smooth, value: filter)
        .huntSheet($openHunt)
        .task { await load() }
        .refreshable { await load() }
    }

    /// The first look through a big library takes hours: how far it has got.
    private func checked(_ progress: CheckProgress) -> some View {
        Text(progress.checkedText).font(.plex(.detail)).monospacedDigit().foregroundStyle(.inkSecondary)
    }

    /// Upgrade all again, only when asking again could help.
    private var retryUpgradeAll: (() -> Void)? {
        guard Starts.shared.isTransient(HuntsModel.upgradeAllID) else { return nil }
        return { upgradeAll() }
    }

    private func row(_ album: UpgradeAlbum) -> some View {
        HStack(spacing: Spacing.m) {
            AlbumLink(row: album) {
                HStack(spacing: Spacing.m) {
                    CoverArt.album(album.cover, artist: album.artist, album: album.title, size: 56, cornerRadius: Radius.md)
                    VStack(alignment: .leading, spacing: Spacing.hair) {
                        Text(album.title)
                            .font(.plex(.rowTitle))
                            .foregroundStyle(.ink)
                            .lineLimit(1)
                        Text(album.artist)
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                            .lineLimit(1)
                        HStack(spacing: Spacing.xxs) {
                            Text(album.quality).foregroundStyle(album.lossy ? Color.inkSecondary : Color.qualityLossless)
                            Image(systemName: "arrow.right").font(.glyph(.caption, weight: .bold)).foregroundStyle(.inkTertiary)
                            Text(album.toLabel).foregroundStyle(album.toIsHiRes ? Color.qualityHiRes : Color.qualityLossless)
                            if album.found != nil {
                                Text("found").foregroundStyle(.inkSecondary)
                            }
                        }
                        .font(.plex(.footnote, weight: .medium))
                        .lineLimit(1)
                        .fixedSize()
                        .padding(.top, Spacing.hair)
                        if let hunt = app.hunts.hunt(artist: album.artist, album: album.title), hunt.didntStart,
                           let reason = hunt.reason {
                            // Upgrade all's reason is said once, over the list (audit D8).
                            if reason == Starts.shared.reason(HuntsModel.upgradeAllID) {
                                Label("Didn't start", systemImage: "exclamationmark.circle.fill")
                                    .font(.plex(.footnote))
                                    .foregroundStyle(.danger)
                            } else {
                                ReasonLine(reason: reason)
                            }
                        }
                    }
                }
            }
            Spacer(minLength: Spacing.xs)
            trailing(album)
        }
        .padding(.vertical, Spacing.xs)
    }

    @ViewBuilder
    private func trailing(_ album: UpgradeAlbum) -> some View {
        if let hunt = app.hunts.hunt(artist: album.artist, album: album.title), !hunt.didntStart,
           hunt.status != .done, hunt.status != .cancelled {
            Button {
                if hunt.status == .review, app.me?.canImport ?? true, let job = hunt.downloadId {
                    Router.shared.openReview(job)
                } else {
                    openHunt = hunt
                }
            } label: {
                HStack(spacing: Spacing.xs) {
                    HuntStatusIcon(hunt: hunt).frame(width: 16, height: 16)
                    Text(hunt.shortLabel).foregroundStyle(hunt.labelColor).lineLimit(1)
                }
                .font(.plex(.detail, weight: .semibold))
            }
            .buttonStyle(.glass)
            .fixedSize()
        } else if app.canHunt {
            // Shows as a hunt at once; a refusal shows its reason on the row.
            Button {
                _ = app.hunts.upgrade(album)
            } label: {
                Text(album.found == nil ? "Upgrade" : "Get")
                    .font(.plex(.detail, weight: .semibold))
            }
            .buttonStyle(.glass)
            .fixedSize()
        }
    }

    private func load() async {
        do {
            upgrades = try await app.api { try await $0.upgrades() }
            error = nil
        } catch {
            self.error = APIError.message(error)
        }
    }

    private var startingAll: Bool { Starts.shared.isStarting(HuntsModel.upgradeAllID) }

    /// The next twenty show as looking at once; a refusal shows its reason under the button.
    private func upgradeAll() {
        app.hunts.upgradeAll(upgrades?.albums ?? [])
    }
}
