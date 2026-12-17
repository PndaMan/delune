import SwiftUI

/// Album art, always square, with continuous corners and a hairline edge so dark covers still
/// read against the night. Built on `RemoteImage` (bearer token, cache, downscaling).
///
///     CoverArt(job.cover, size: CoverSize.row)                 // a row
///     CoverArt(album.cover, cornerRadius: Radius.xxl)          // fills its width, e.g. a hero
///     CoverArt.folder(artist: c.parent, album: c.title)        // a Soulseek folder: looks the release up
struct CoverArt: View {
    enum Source: Equatable {
        case address(String?)
        case folder(artist: String?, album: String, context: String?)
    }

    var source: Source
    /// A fixed side length; nil fills the width it's offered.
    var size: CGFloat?
    /// Defaults to 10 for small covers (64 pt and under) and 14 above.
    var cornerRadius: CGFloat?
    /// Download progress (0...1) shown as a ring over the cover; nil for none.
    var progress: Double?

    init(_ address: String?, size: CGFloat? = nil, cornerRadius: CGFloat? = nil, progress: Double? = nil) {
        self.source = .address(address)
        self.size = size
        self.cornerRadius = cornerRadius
        self.progress = progress
    }

    static func folder(
        artist: String?, album: String, context: String? = nil, size: CGFloat? = nil, cornerRadius: CGFloat? = nil,
        progress: Double? = nil
    ) -> CoverArt {
        var art = CoverArt(nil, size: size, cornerRadius: cornerRadius, progress: progress)
        art.source = .folder(artist: artist, album: album, context: context)
        return art
    }

    /// The cover the server sent when there is one, else the server's lookup for the album.
    static func album(
        _ cover: String?, artist: String?, album: String, size: CGFloat? = nil, cornerRadius: CGFloat? = nil,
        progress: Double? = nil
    ) -> CoverArt {
        if let cover {
            return CoverArt(cover, size: size, cornerRadius: cornerRadius, progress: progress)
        }
        return .folder(artist: artist, album: album, size: size, cornerRadius: cornerRadius, progress: progress)
    }

    private var radius: CGFloat {
        cornerRadius ?? ((size ?? .infinity) <= 64 ? Radius.lg : Radius.xl)
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        Color.clear
            .aspectRatio(1, contentMode: .fit)
            .frame(width: size, height: size)
            .overlay {
                switch source {
                case .address(let address):
                    RemoteImage(address: address, maxPixels: pixels, cornerRadius: 0)
                case .folder(let artist, let album, let context):
                    FolderArtwork(artist: artist, album: album, context: context, large: (size ?? 200) > 120, cornerRadius: 0)
                }
            }
            .overlay {
                if let progress { ProgressRing(progress: progress) }
            }
            .clipShape(shape)
            .overlay(shape.strokeBorder(.hairline, lineWidth: 1))
    }

    private var pixels: CGFloat { (size ?? 400) * 3 }
}

/// What a cover shows until (or unless) it loads: a quiet tile with a disc.
struct CoverPlaceholder: View {
    var body: some View {
        GeometryReader { proxy in
            ZStack {
                Rectangle().fill(.washMuted)
                Image(systemName: "opticaldisc")
                    .font(.system(size: max(12, proxy.size.width * 0.3), weight: .light))
                    .foregroundStyle(.inkTertiary)
            }
        }
    }
}

/// Download progress over a cover: the cover dims and a thin ring fills. No bar, no numbers.
struct ProgressRing: View {
    var progress: Double

    var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            let line = max(2.5, side * 0.06)
            ZStack {
                Rectangle().fill(.black.opacity(0.42))
                Circle()
                    .stroke(.white.opacity(0.18), lineWidth: line)
                    .padding(side * 0.26)
                Circle()
                    .trim(from: 0, to: max(0.02, min(1, progress)))
                    .stroke(.ink, style: StrokeStyle(lineWidth: line, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .padding(side * 0.26)
                    .animation(.smooth, value: progress)
            }
        }
        .accessibilityElement()
        .accessibilityLabel("\(Int((progress * 100).rounded())) percent downloaded")
    }
}

#Preview("Covers") {
    let album = DemoCatalogue.okComputer
    ScrollView {
        VStack(alignment: .leading, spacing: Spacing.xl) {
            CoverArt(album.cover, cornerRadius: Radius.xxl)
            HStack(spacing: Spacing.s) {
                CoverArt(DemoCatalogue.untrue.cover, size: CoverSize.small)
                CoverArt(DemoCatalogue.rounds.cover, size: CoverSize.row, progress: 0.62)
                CoverArt(nil, size: CoverSize.row)
                CoverArt(DemoCatalogue.desire.cover, size: 96)
            }
        }
        .padding(Spacing.page)
    }
    .nightSky()
    .environment(AppModel.shared)
}
