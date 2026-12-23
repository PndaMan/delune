import SwiftUI

/// Your own Bandcamp: sign in on bandcamp.com's page (delune keeps the session cookie it sets),
/// see what you've bought, and fetch any of it for review (web: bandcamp.tsx). The cookie field
/// stays one tap away for anyone who'd rather paste it.
struct BandcampSettingsView: View {
    @Environment(AppModel.self) private var app
    @State private var account: BandcampAccount?
    @State private var purchases: [BandcampPurchase] = []
    @State private var error: APIError?
    @State private var problem: String?
    @State private var cookie = ""
    @State private var busy = false
    @State private var format: BandcampFormat = .flac
    @State private var fetching: Set<String> = []
    @State private var confirmingUnlink = false
    /// Bandcamp's own sign-in page, pushed here (not a sheet over Profile).
    @State private var signingIn = false
    @State private var pasting = false

    var body: some View {
        SettingsPage("Bandcamp") {
            SettingsLoad(value: account, error: nil, failure: error, retry: { Task { await load() } }) { account in
                if account.linked {
                    linked(account)
                } else {
                    link
                }
                if let problem {
                    Text(problem).font(.plex(.footnote)).foregroundStyle(.danger).titleRow()
                }
            }
        }
        // No pull to refresh inside Profile's sheet: the page loads as it shows, and Check again
        // fetches purchases.
        .task { await load() }
        // While purchases are being fetched, check back until they're in.
        .task(id: account?.syncing == true) {
            while account?.syncing == true, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                await load()
            }
        }
        .confirmationDialog("Unlink Bandcamp?", isPresented: $confirmingUnlink, titleVisibility: .visible) {
            Button("Unlink", role: .destructive) {
                act { try await $0.unlinkBandcamp() }
            }
        }
        .navigationDestination(isPresented: $signingIn) {
            BandcampLoginPage { identity in
                signingIn = false
                act { try await $0.linkBandcamp(cookie: identity) }
            }
        }
    }

    // MARK: Not linked

    @ViewBuilder
    private var link: some View {
        Button { signingIn = true } label: {
            HStack(spacing: Spacing.xs) {
                if busy { InlineSpinner(tint: .onBrand) }
                Text("Sign in to Bandcamp")
            }
            .frame(maxWidth: .infinity)
        }
        .font(.plex(.bodyMedium))
        .buttonStyle(.glassProminent)
        .tint(.brand)
        .controlSize(.large)
        .disabled(busy)
        .padding(.vertical, Spacing.s)
        .titleRow()
        if pasting {
            cookieField
        } else {
            Button("Paste a cookie instead") { withAnimation(.smooth) { pasting = true } }
                .font(.plex(.footnote, weight: .semibold))
                .foregroundStyle(.inkSecondary)
                .buttonStyle(.plain)
                .frame(maxWidth: .infinity)
                .titleRow()
        }
    }

    /// For people who'd rather paste the `identity` cookie from a signed-in browser.
    private var cookieField: some View {
        HStack(spacing: Spacing.s) {
            SecureField("Identity cookie", text: $cookie)
                .font(.plex(.body))
                .textContentType(.password)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onSubmit(linkAccount)
            Button(action: linkAccount) {
                if busy { InlineSpinner(tint: .onBrand) } else { Text("Link") }
            }
            .font(.plex(.bodyMedium))
            .buttonStyle(.glassProminent)
            .tint(.brand)
            .disabled(cookie.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busy)
        }
        .padding(.vertical, Spacing.s)
        .flatListRow()
    }

    private func linkAccount() {
        let value = cookie.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { return }
        act { try await $0.linkBandcamp(cookie: value) } done: { cookie = "" }
    }

    // MARK: Linked

    @ViewBuilder
    private func linked(_ account: BandcampAccount) -> some View {
        HStack(spacing: Spacing.s) {
            VStack(alignment: .leading, spacing: Spacing.hair) {
                Text(account.name ?? account.username ?? "Bandcamp")
                    .plexStyle(.headline)
                    .foregroundStyle(.ink)
                    .lineLimit(1)
                Group {
                    if account.syncing {
                        StatusLine(text: "Fetching purchases", color: .inkSecondary, spinning: true)
                    } else {
                        Text(Format.plural(account.purchases, "purchase"))
                            .font(.plex(.footnote))
                            .foregroundStyle(.inkSecondary)
                    }
                }
            }
            Spacer(minLength: Spacing.xs)
            Button { act { try await $0.syncBandcamp() } } label: {
                Image(systemName: "arrow.clockwise").symbolEffect(.rotate, isActive: account.syncing)
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .disabled(account.syncing || busy)
            .accessibilityLabel("Check again")
            Button("Unlink") { confirmingUnlink = true }
                .rowButton()
                .disabled(busy)
        }
        .padding(.vertical, Spacing.xs)
        .titleRow()

        if let issue = account.problem {
            Label(issue, systemImage: "exclamationmark.circle")
                .font(.plex(.footnote))
                .foregroundStyle(.danger)
                .titleRow()
        }

        if !purchases.isEmpty {
            Section {
                ForEach(purchases) { purchase in
                    FlatRow(purchase.title, detail: purchase.artist) {
                        CoverArt(purchase.art, size: CoverSize.row)
                    } trailing: {
                        trailing(purchase)
                    }
                    .flatListRow()
                }
            } header: {
                HStack {
                    SettingsHeader("Purchases")
                    Spacer()
                    if app.canDownload {
                        Picker("Format", selection: $format) {
                            ForEach(BandcampFormat.allCases) { Text($0.label).tag($0) }
                        }
                        .pickerStyle(.menu)
                        .tint(.inkSecondary)
                        .padding(.top, Spacing.l)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func trailing(_ purchase: BandcampPurchase) -> some View {
        let job = purchase.job.flatMap { app.downloads.job(id: $0) }
        if let job, job.status == .downloading || job.status == .queued {
            Text("Downloading").font(.plex(.footnote)).foregroundStyle(.statusBusy)
        } else if let job, job.status == .imported {
            Image(systemName: "checkmark").font(.glyph(.detail, weight: .semibold)).foregroundStyle(.statusGood)
                .accessibilityLabel("In your library")
        } else if let job, job.status == .ready {
            Text("Ready to check").font(.plex(.footnote)).foregroundStyle(.warning)
        } else if purchase.downloadable, app.canDownload {
            Button { fetch(purchase) } label: {
                if fetching.contains(purchase.id) { InlineSpinner(.mini) } else { Text(job == nil ? "Get" : "Try again") }
            }
            .font(.plex(.bodyMedium))
            .buttonStyle(.glass)
            .controlSize(.small)
            .disabled(fetching.contains(purchase.id))
        } else if let address = purchase.url, let url = URL(string: address) {
            Link(destination: url) {
                Image(systemName: "arrow.up.right")
            }
            .buttonStyle(.glass)
            .buttonBorderShape(.circle)
            .controlSize(.small)
            .accessibilityLabel("Open on Bandcamp")
        }
    }

    // MARK: Changes

    private func load() async {
        do {
            let fresh = try await app.api { try await $0.bandcampAccount() }
            account = fresh
            error = nil
            if fresh.linked, fresh.purchases > 0, let list = try? await app.api({ try await $0.bandcampPurchases() }) {
                withAnimation(.smooth) { purchases = list }
            } else if !fresh.linked {
                purchases = []
            }
        } catch {
            let failed = APIError.from(error)
            if !failed.isCancelled, account == nil { self.error = failed }
        }
    }

    private func act(_ op: @escaping @Sendable (any DeluneAPI) async throws -> BandcampAccount, done: (@MainActor () -> Void)? = nil) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                account = try await app.api { try await op($0) }
                Haptics.success()
                done?()
                await load()
            } catch {
                Haptics.error()
                problem = APIError.message(error)
            }
        }
    }

    private func fetch(_ purchase: BandcampPurchase) {
        fetching.insert(purchase.id)
        let format = format
        Task {
            do {
                _ = try await app.api { try await $0.downloadPurchase(purchase.id, format: format) }
                Haptics.success()
                await app.downloads.refresh()
                await load()
            } catch {
                Haptics.error()
                problem = APIError.message(error)
            }
            fetching.remove(purchase.id)
        }
    }
}
