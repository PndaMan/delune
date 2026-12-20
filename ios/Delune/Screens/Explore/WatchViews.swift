import SwiftUI

// What delune watches for you: Out now and concerts in Explore, concerts on artist pages, your
// concert city in Profile, and upgrades for admins.

// MARK: - Explore rows

/// Out now: new albums from artists you follow or play, each with Get best copy.
struct OutNowSection: View {
    let picks: [Pick]

    var body: some View {
        SectionHeader("Out now").padding(.horizontal, Spacing.page)
        Shelf {
            ForEach(picks) { pick in
                PickCard(pick: pick, width: 150)
            }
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
                    .font(.plex(size: 13, weight: .semibold, relativeTo: .footnote))
                    .foregroundStyle(.brand)
                    .lineLimit(1)
                    .padding(.top, Spacing.xs)
                Text(concert.artist)
                    .font(.plex(size: 15, weight: .medium, relativeTo: .subheadline))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                    .padding(.top, 2)
                if let venue = concert.venue {
                    Text(venue)
                        .font(.plex(size: 12.5, weight: .regular, relativeTo: .footnote))
                        .foregroundStyle(.inkSecondary)
                        .lineLimit(1)
                        .padding(.top, 2)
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
            VStack(spacing: 2) {
                Text(concert.dayNumber)
                    .font(.plex(size: 22, weight: .semibold, relativeTo: .title3))
                    .foregroundStyle(.ink)
                    .monospacedDigit()
                Text(concert.month)
                    .font(.plex(size: 12, weight: .medium, relativeTo: .caption))
                    .foregroundStyle(.inkSecondary)
            }
            .frame(width: 44)
            VStack(alignment: .leading, spacing: 2) {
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
                        .font(.plex(size: 14.5, weight: .semibold, relativeTo: .subheadline))
                }
                .buttonStyle(.glass)
                .fixedSize()
            }
        }
        .padding(.vertical, 12)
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
                            .padding(.vertical, 12)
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
                        .padding(.vertical, 12)
                        .flatListRow()
                    Button {
                        Task { await save(typed) }
                    } label: {
                        HStack(spacing: 6) {
                            if saving { ProgressView().controlSize(.small).tint(.onBrand) }
                            Text("Turn on")
                        }
                        .font(.plex(size: 16, weight: .semibold, relativeTo: .headline))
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
    @State private var starting: Set<String> = []
    @State private var startingAll = false
    @State private var problem: String?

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
                } else {
                    if mixed {
                        Picker("Show", selection: $filter) {
                            ForEach(Filter.allCases) { Text($0.rawValue).tag($0) }
                        }
                        .pickerStyle(.segmented)
                        .titleRow()
                    }
                    HStack {
                        Text(shown.count == 1 ? "1 album" : "\(shown.count) albums")
                            .font(.plex(.rowTitle))
                            .foregroundStyle(.inkSecondary)
                        Spacer()
                        if app.canHunt {
                            Button {
                                Task { await upgradeAll() }
                            } label: {
                                HStack(spacing: 6) {
                                    if startingAll {
                                        ProgressView().controlSize(.small).tint(.onBrand)
                                    } else {
                                        Image(systemName: "arrow.up").font(.system(size: 13, weight: .bold))
                                    }
                                    Text("Upgrade all")
                                }
                                .font(.plex(size: 15, weight: .semibold, relativeTo: .subheadline))
                            }
                            .buttonStyle(.glassProminent)
                            .disabled(startingAll)
                        }
                    }
                    .padding(.top, Spacing.s)
                    .titleRow()
                    if let problem {
                        Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                    }
                    ForEach(shown) { album in
                        row(album).flatListRow()
                    }
                }
            }
        }
        .animation(.smooth, value: filter)
        .task { await load() }
        .refreshable { await load() }
    }

    private func row(_ album: UpgradeAlbum) -> some View {
        HStack(spacing: Spacing.m) {
            CoverArt.album(album.cover, artist: album.artist, album: album.title, size: 56, cornerRadius: Radius.md)
            VStack(alignment: .leading, spacing: 2) {
                Text(album.title)
                    .font(.plex(.rowTitle))
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Text(album.artist)
                    .font(.plex(.detail))
                    .foregroundStyle(.inkSecondary)
                    .lineLimit(1)
                HStack(spacing: 4) {
                    Text(album.quality).foregroundStyle(album.lossy ? Color.inkSecondary : Color.qualityLossless)
                    Image(systemName: "arrow.right").font(.system(size: 10, weight: .bold)).foregroundStyle(.inkTertiary)
                    Text(album.targetLabel).foregroundStyle(album.target == .hiRes ? Color.qualityHiRes : Color.qualityLossless)
                }
                .font(.plex(size: 12.5, weight: .medium, relativeTo: .footnote))
                .lineLimit(1)
                .fixedSize()
                .padding(.top, 2)
            }
            Spacer(minLength: Spacing.xs)
            trailing(album)
        }
        .padding(.vertical, 8)
    }

    @ViewBuilder
    private func trailing(_ album: UpgradeAlbum) -> some View {
        if let hunt = app.hunts.hunt(artist: album.artist, album: album.title), hunt.status != .done, hunt.status != .cancelled {
            Button {
                Router.shared.go(hunt.status == .review ? .review : .tab(.downloads))
            } label: {
                HStack(spacing: 6) {
                    HuntStatusIcon(hunt: hunt).frame(width: 16, height: 16)
                    Text(hunt.shortLabel).foregroundStyle(hunt.labelColor).lineLimit(1)
                }
                .font(.plex(size: 13.5, weight: .semibold, relativeTo: .subheadline))
            }
            .buttonStyle(.glass)
            .fixedSize()
        } else if app.canHunt {
            Button {
                Task { await upgrade(album) }
            } label: {
                Group {
                    if starting.contains(album.id) {
                        ProgressView().controlSize(.small)
                    } else {
                        Text("Upgrade")
                    }
                }
                .font(.plex(size: 13.5, weight: .semibold, relativeTo: .subheadline))
            }
            .buttonStyle(.glass)
            .disabled(starting.contains(album.id))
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

    private func upgrade(_ album: UpgradeAlbum) async {
        starting.insert(album.id)
        problem = nil
        defer { starting.remove(album.id) }
        do {
            let id = album.id
            let hunt = try await app.api { try await $0.upgrade(id) }
            app.hunts.upsert(hunt)
            Haptics.success()
        } catch {
            problem = APIError.message(error)
            Haptics.error()
        }
    }

    private func upgradeAll() async {
        startingAll = true
        problem = nil
        defer { startingAll = false }
        do {
            _ = try await app.api { try await $0.upgradeAll() }
            await app.hunts.refresh()
            Haptics.success()
        } catch {
            problem = APIError.message(error)
            Haptics.error()
        }
    }
}
