import Foundation
#if canImport(SwiftUI)
    import SwiftUI
#endif

/// What a cover says about its album, like the web's `Cover` status (web/src/components/cover.tsx):
/// greyed with a ring while a copy downloads, tinted green with a tick once it's in the library,
/// a gold tick when the library has only some of it. No words on the cover.
enum CoverState: Equatable, Sendable {
    /// A copy is queued or downloading; 0...1.
    case downloading(Double)
    /// delune is getting it (a best-copy hunt looking or checking): the ring turns.
    case getting
    case inLibrary
    /// The library has some of its tracks.
    case partial
}

extension AppModel {
    /// A cover's state from what's live here: hunts and downloads (which update on their events)
    /// win over what the library holds, as on the web (lib/library.ts `coverStatus`). A hunt that
    /// finished means the library has it, so a page loaded before then doesn't offer it again.
    func coverState(artist: String?, album: String, inLibrary: Bool = false) -> CoverState? {
        let a = Self.coverKey(artist ?? "")
        let t = Self.coverKey(album)
        let job = downloads.jobs.first {
            $0.status != .cancelled && Self.coverKey($0.parent ?? "") == a && Self.coverKey(Format.albumName($0.title)) == t
        }
        if let job, job.status == .queued || job.status == .downloading { return .downloading(job.progress) }
        if let hunt = hunts.hunt(artist: artist ?? "", album: album) {
            if hunt.status == .downloading, let running = hunt.downloadId.flatMap({ downloads.job(id: $0) }) {
                return .downloading(running.progress)
            }
            if hunt.isBusy { return .getting }
        }
        if inLibrary || job?.status == .imported || hunts.finished(artist: artist ?? "", album: album) { return .inLibrary }
        return nil
    }

    /// A Soulseek folder's state: its own download, then what the library holds of its tracks.
    func coverState(for candidate: Candidate, holding: LibraryHolding? = nil) -> CoverState? {
        if let job = downloads.job(for: candidate) {
            if job.status == .queued || job.status == .downloading { return .downloading(job.progress) }
            if job.status == .imported { return .inLibrary }
        }
        return LibraryCopy.state(holding, audio: candidate.audio)
    }

    nonisolated static func coverKey(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }
}

#if canImport(SwiftUI)
/// The overlay itself, sized by the cover it sits on.
struct CoverStateOverlay: View {
    let state: CoverState
    @State private var turning = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height)
            switch state {
            case .downloading(let progress):
                ring(side: side, trim: max(0.02, min(1, progress)), spins: false)
            case .getting:
                ring(side: side, trim: 0.28, spins: !reduceMotion)
            case .inLibrary:
                tick(side: side, colour: .qualityLossless, wash: AnyShapeStyle(Color.qualityLossless.opacity(0.30)))
            case .partial:
                tick(side: side, colour: .warning, wash: AnyShapeStyle(
                    LinearGradient(colors: [.warning.opacity(0.55), .clear], startPoint: .bottomTrailing, endPoint: .center)))
            }
        }
        .allowsHitTesting(false)
        .accessibilityElement()
        .accessibilityLabel(label)
    }

    private var label: String {
        switch state {
        case .downloading(let progress): "\(Int((progress * 100).rounded())) percent downloaded"
        case .getting: "Getting it"
        case .inLibrary: "In your library"
        case .partial: "Partly in your library"
        }
    }

    private func ring(side: CGFloat, trim: Double, spins: Bool) -> some View {
        let line = max(2.5, side * 0.06)
        return ZStack {
            Rectangle().fill(.black.opacity(0.35))
            Circle()
                .stroke(.white.opacity(0.25), lineWidth: line)
                .padding(side * 0.21)
            Circle()
                .trim(from: 0, to: trim)
                .stroke(.white, style: StrokeStyle(lineWidth: line, lineCap: .round))
                .rotationEffect(.degrees(-90 + (turning ? 360 : 0)))
                .padding(side * 0.21)
                .shadow(color: .black.opacity(0.6), radius: 3, y: 1)
                .animation(.smooth, value: trim)
                .onAppear {
                    guard spins else { return }
                    withAnimation(.linear(duration: 1.1).repeatForever(autoreverses: false)) { turning = true }
                }
        }
    }

    private func tick(side: CGFloat, colour: Color, wash: AnyShapeStyle) -> some View {
        let badge = min(24, max(16, side * 0.38))
        return ZStack(alignment: .bottomTrailing) {
            Rectangle().fill(wash)
            Image(systemName: "checkmark")
                .font(.system(size: badge * 0.55, weight: .heavy)) // type-scale: fixed
                .foregroundStyle(Color.ground)
                .frame(width: badge, height: badge)
                .background(colour, in: Circle())
                .shadow(color: .black.opacity(0.5), radius: 2, y: 1)
                .padding(side * 0.07)
        }
    }
}
#endif
