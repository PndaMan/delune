import SwiftUI
import UIKit

/// Loads images through the API client: server-relative addresses (`/api/v1/artwork/image?...`)
/// need the bearer token, which AsyncImage can't send. Decoded images are kept in memory.
actor ImageLoader {
    static let shared = ImageLoader()

    private let cache = NSCache<NSURL, UIImage>()
    private var inFlight: [URL: Task<UIImage?, Never>] = [:]

    init() {
        cache.countLimit = 300
    }

    func image(_ url: URL, client: any DeluneAPI, maxPixels: CGFloat) async -> UIImage? {
        if let cached = cache.object(forKey: url as NSURL) { return cached }
        if let running = inFlight[url] { return await running.value }
        let task = Task<UIImage?, Never> {
            guard let data = try? await client.imageData(url), let image = UIImage(data: data) else { return nil }
            let longest = max(image.size.width * image.scale, image.size.height * image.scale)
            // Decoded here, off the main thread, so scrolling a shelf doesn't stall drawing it.
            guard longest > maxPixels else { return await image.byPreparingForDisplay() ?? image }
            let scale = maxPixels / longest
            let size = CGSize(width: image.size.width * image.scale * scale, height: image.size.height * image.scale * scale)
            return await image.byPreparingThumbnail(ofSize: size) ?? image
        }
        inFlight[url] = task
        let image = await task.value
        inFlight[url] = nil
        if let image { cache.setObject(image, forKey: url as NSURL) }
        return image
    }
}

/// Album art (or any server image), square by default, with a quiet placeholder.
struct RemoteImage: View {
    let address: String?
    var maxPixels: CGFloat = 600
    var cornerRadius: CGFloat = 8

    @Environment(AppModel.self) private var app
    @State private var image: UIImage?

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFill()
                    .transition(.opacity)
            } else {
                CoverPlaceholder()
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        .task(id: address) {
            guard let address, let client = app.client, let url = client.resolve(address) else {
                image = nil
                return
            }
            let loaded = await ImageLoader.shared.image(url, client: client, maxPixels: maxPixels)
            withAnimation(.easeOut(duration: 0.2)) { image = loaded }
        }
    }
}

/// Artwork for a Soulseek folder: asks the server which release it is, then shows its cover.
struct FolderArtwork: View {
    let artist: String?
    let album: String
    var context: String?
    var large = false
    var cornerRadius: CGFloat = 8

    @Environment(AppModel.self) private var app
    @State private var artwork: Artwork?

    var body: some View {
        RemoteImage(
            address: large ? artwork?.cover : artwork?.thumb,
            maxPixels: large ? 1200 : 300,
            cornerRadius: cornerRadius
        )
        .task(id: "\(artist ?? "")|\(album)") {
            let (artist, album, context, app) = (artist, album, context, app)
            artwork = await ArtworkCache.shared.lookup(artist: artist, album: album, context: context) {
                // nil: the lookup failed (try again next time). .some(nil): no artwork (remember that).
                do {
                    let found = try await app.api { try await $0.artwork(artist: artist, album: album, context: context) }
                    return .some(found)
                } catch {
                    return nil
                }
            }
        }
    }
}

/// One lookup per release per session, like the web UI's `staleTime: Infinity`.
actor ArtworkCache {
    static let shared = ArtworkCache()
    private var found: [String: Artwork?] = [:]

    func lookup(
        artist: String?, album: String, context: String?,
        fetch: @Sendable () async -> Artwork??
    ) async -> Artwork? {
        let key = "\(artist ?? "")|\(album)|\(context ?? "")"
        if let hit = found[key] { return hit }
        guard let result = await fetch() else { return nil }
        found[key] = result
        return result
    }
}
