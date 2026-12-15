import SwiftUI

/// "Get best copy": delune finds the best complete copy of an album, downloads it, checks every
/// track and tries someone else's copy when one fails. Once it's going, this says where it's got
/// to (web: best-copy.tsx).
struct BestCopyButton: View {
    let artist: String
    let album: String
    var year: Int? = nil
    var cover: String? = nil
    var prominent = true

    @Environment(AppModel.self) private var app
    @State private var quality: MinQuality = .lossless
    @State private var starting = false
    @State private var problem: String?

    var body: some View {
        if app.canHunt, !artist.isEmpty, !album.isEmpty {
            if let hunt = app.hunts.hunt(artist: artist, album: album) {
                HuntStatusButton(hunt: hunt)
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 10) {
                        startButton
                        qualityMenu
                    }
                    if let problem {
                        Text(problem).font(.footnote).foregroundStyle(.red)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var startButton: some View {
        let button = Button(action: start) {
            Group {
                if starting { ProgressView() } else { Label("Get best copy", systemImage: "arrow.down") }
            }
            .font(.headline)
            .frame(maxWidth: .infinity)
            .frame(height: 50)
        }
        .buttonBorderShape(.roundedRectangle(radius: 14))
        .disabled(starting)
        if prominent {
            button.buttonStyle(.borderedProminent)
        } else {
            button.buttonStyle(.bordered)
        }
    }

    private var qualityMenu: some View {
        Menu {
            Picker("Lowest quality", selection: $quality) {
                ForEach(MinQuality.allCases.filter { $0 != .any }) { Text($0.shortLabel).tag($0) }
            }
        } label: {
            HStack(spacing: 5) {
                Text(quality == .any ? "Any quality" : quality.shortLabel)
                Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold))
            }
            .font(.subheadline.weight(.medium))
            .frame(height: 50)
            .padding(.horizontal, 4)
        }
        .menuStyle(.button)
        .buttonStyle(.bordered)
        .buttonBorderShape(.roundedRectangle(radius: 14))
        .fixedSize()
        .disabled(starting)
        .accessibilityLabel("Lowest quality")
        .accessibilityValue(quality.shortLabel)
    }

    private func start() {
        starting = true
        problem = nil
        let request = HuntRequest(artist: artist, album: album, year: year, cover: cover, minQuality: quality)
        Task {
            defer { starting = false }
            do {
                try await app.hunts.start(request)
            } catch {
                problem = APIError.from(error).localizedDescription
            }
        }
    }
}

/// A hunt under way, where the "Get best copy" button was. Opens Downloads (or Review once it's ready).
struct HuntStatusButton: View {
    let hunt: Hunt
    @Environment(AppModel.self) private var app

    private var job: DownloadJob? { hunt.downloadId.flatMap { app.downloads.job(id: $0) } }

    var body: some View {
        Button {
            Router.shared.go(.tab(hunt.status == .review ? .review : .downloads))
        } label: {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    HuntStatusIcon(hunt: hunt)
                    Text(hunt.label)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(hunt.labelColor)
                        .lineLimit(2)
                    Spacer(minLength: 0)
                }
                if hunt.status == .downloading, let job, job.isRunning {
                    ProgressView(value: job.progress)
                        .tint(Color.accentColor)
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        }
        .buttonStyle(.plain)
    }
}

/// A small spinner while a hunt is busy, otherwise a mark for where it stopped.
struct HuntStatusIcon: View {
    let hunt: Hunt

    var body: some View {
        if hunt.isBusy {
            ProgressView().controlSize(.small)
        } else {
            Image(systemName: symbol)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(hunt.labelColor)
        }
    }

    private var symbol: String {
        switch hunt.status {
        case .review, .done: "checkmark.circle.fill"
        case .needsPick: "hand.point.up.left.fill"
        case .watching: "clock"
        case .cancelled: "stop.circle"
        default: "circle.dotted"
        }
    }
}

extension Hunt {
    var labelColor: Color {
        switch status {
        case .review, .done: .green
        case .needsPick: QualityTier.hiRes.color
        default: .secondary
        }
    }
}
