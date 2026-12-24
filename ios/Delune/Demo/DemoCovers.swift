import Foundation
#if canImport(UIKit)
    import UIKit
#endif

/// Album covers for the demo, drawn in code: a two-colour gradient and one simple shape, chosen
/// from a hash of the artist and album so the same album always gets the same cover.
enum DemoCovers {
    /// The address a fixture uses for an album's cover; `png(for:)` draws it.
    static func address(artist: String, album: String) -> String {
        var components = URLComponents()
        components.path = "/api/v1/artwork/image"
        components.queryItems = [URLQueryItem(name: "artist", value: artist), URLQueryItem(name: "album", value: album)]
        return components.string ?? "/api/v1/artwork/image"
    }

    #if canImport(UIKit)
    static func png(for url: URL) -> Data? {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        let seed: String
        if url.path.contains("/avatars/") {
            seed = "avatar " + url.lastPathComponent
        } else {
            let artist = items.first { $0.name == "artist" }?.value ?? ""
            let album = items.first { $0.name == "album" }?.value ?? url.absoluteString
            seed = artist + "\u{1F}" + album
        }
        return draw(seed: seed, size: 600).pngData()
    }

    private static let palettes: [(UInt32, UInt32, UInt32)] = [
        (0x2B3A67, 0xC9A66B, 0xF2CF7E),
        (0x5B1E3A, 0xE07A3F, 0xF6A04D),
        (0x1F4E5A, 0x8FDCC6, 0xEFE9D6),
        (0x3D2C6B, 0xAB9DFF, 0xFF9EC7),
        (0x14213D, 0x3A6EA5, 0xEFE9D6),
        (0x6B2D2D, 0xD9534F, 0xFFBE73),
        (0x23395B, 0x8CBCFF, 0xF2CF7E),
        (0x2E4A2F, 0x9EE29A, 0xF4F1DE),
        (0x40263F, 0xB56576, 0xEAAC8B),
        (0x111827, 0x6B7280, 0xF9FAFB),
    ]

    static func draw(seed: String, size: CGFloat) -> UIImage {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in seed.lowercased().utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01B3
        }
        let colours = palettes[Int(hash % UInt64(palettes.count))]
        let (deep, mid, light) = (rgb(colours.0), rgb(colours.1), rgb(colours.2))
        let motif = Int((hash >> 8) % 6)
        let jitter = CGFloat((hash >> 16) % 1000) / 1000

        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: CGSize(width: size, height: size), format: format).image { context in
            let cg = context.cgContext
            let gradient = CGGradient(
                colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [deep.cgColor, mid.cgColor] as CFArray,
                locations: [0, 1])!
            cg.drawLinearGradient(
                gradient, start: CGPoint(x: size * jitter, y: 0), end: CGPoint(x: size * (1 - jitter), y: size),
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])

            light.setFill()
            light.setStroke()
            switch motif {
            case 0: // a sun
                let r = size * (0.16 + jitter * 0.1)
                cg.fillEllipse(in: CGRect(x: size * 0.3 - r, y: size * 0.42 - r, width: r * 2, height: r * 2))
            case 1: // a horizon
                cg.fillEllipse(in: CGRect(x: -size * 0.2, y: size * (0.62 + jitter * 0.1), width: size * 1.4, height: size * 0.7))
            case 2: // a tilted card
                cg.saveGState()
                cg.translateBy(x: size * 0.5, y: size * 0.52)
                cg.rotate(by: (jitter - 0.5) * 0.6)
                cg.fill(CGRect(x: -size * 0.24, y: -size * 0.17, width: size * 0.48, height: size * 0.34))
                cg.restoreGState()
            case 3: // rings
                cg.setLineWidth(size * 0.025)
                for i in 1...4 {
                    let r = size * 0.09 * CGFloat(i)
                    cg.strokeEllipse(in: CGRect(x: size * 0.5 - r, y: size * 0.5 - r, width: r * 2, height: r * 2))
                }
            case 4: // stripes
                for i in 0..<5 {
                    let y = size * (0.2 + 0.13 * CGFloat(i))
                    cg.setAlpha(1 - CGFloat(i) * 0.17)
                    cg.fill(CGRect(x: size * 0.14, y: y, width: size * (0.72 - jitter * 0.2), height: size * 0.05))
                }
                cg.setAlpha(1)
            default: // a crescent
                let r = size * 0.22
                let center = CGPoint(x: size * 0.55, y: size * 0.45)
                cg.fillEllipse(in: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2))
                deep.withAlphaComponent(0.95).setFill()
                cg.fillEllipse(in: CGRect(x: center.x - r * 0.55, y: center.y - r * 1.05, width: r * 2, height: r * 2))
            }

            // A few stars, like the web's mock covers.
            UIColor.white.withAlphaComponent(0.7).setFill()
            for i in 0..<3 {
                let x = CGFloat((hash >> (20 + i * 7)) % 100) / 100 * size
                let y = CGFloat((hash >> (24 + i * 5)) % 100) / 100 * size * 0.5
                cg.fillEllipse(in: CGRect(x: x, y: y, width: 3, height: 3))
            }
        }
    }

    private static func rgb(_ hex: UInt32) -> UIColor {
        UIColor(
            red: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
    }
    #else
    static func png(for url: URL) -> Data? { nil }
    #endif
}
