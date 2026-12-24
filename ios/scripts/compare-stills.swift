// Compares pictures drawn by StillsTests with the same screens on the simulator's display:
//   swiftc -O -parse-as-library ios/scripts/compare-stills.swift -o compare && ./compare <folder>
// For every <screen>-real.png it reads the words in both pictures and measures how much of the screen
// differs, and prints one line per screen. Words on the display that a still lacks are a warning:
// something didn't draw. The status bar is left out; stills never have it.
import AppKit
import Vision

/// Points from the top that belong to the status bar (iPhone 17 Pro is 402 points wide).
let statusBar = 62.0 / 874.0

func load(_ url: URL) -> CGImage? {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
    return CGImageSourceCreateImageAtIndex(source, 0, nil)
}

/// Words in the picture, below the status bar, lowercased, with where each is (0 at the top, in percent).
func words(_ image: CGImage) -> [String: Int] {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    // Half size reads as well, in a fraction of the time.
    let size = (image.width / 2, image.height / 2)
    let context = CGContext(data: nil, width: size.0, height: size.1, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    context.interpolationQuality = .high
    context.draw(image, in: CGRect(x: 0, y: 0, width: size.0, height: size.1))
    guard let small = context.makeImage() else { return [:] }
    try? VNImageRequestHandler(cgImage: small).perform([request])
    var found: [String: Int] = [:]
    for line in request.results ?? [] {
        let top = 1 - line.boundingBox.maxY
        guard top > statusBar, let text = line.topCandidates(1).first?.string else { continue }
        for word in text.lowercased().split(whereSeparator: { !$0.isLetter && !$0.isNumber }) where word.count > 2 {
            found[String(word)] = Int(top * 100)
        }
    }
    return found
}

/// The picture as `columns` × `rows` cells of colour.
let (columns, rows) = (20, 44)
func cells(_ image: CGImage, _ columns: Int = columns, _ rows: Int = rows) -> [UInt8] {
    var data = [UInt8](repeating: 0, count: columns * rows * 4)
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let context = CGContext(data: &data, width: columns, height: rows, bitsPerComponent: 8, bytesPerRow: columns * 4,
                            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    context.draw(image, in: CGRect(x: 0, y: 0, width: columns, height: rows))
    return data
}

@main enum CompareStills {
    static func main() {
        let folder = URL(filePath: CommandLine.arguments.dropFirst().first ?? ".")
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
            .filter { $0.hasSuffix("-real.png") }.map { String($0.dropLast("-real.png".count)) }.sorted()

        let lock = NSLock()
        nonisolated(unsafe) var lines: [String: String] = [:]
        DispatchQueue.concurrentPerform(iterations: names.count) { i in
            let name = names[i]
            var line: String
            if let still = load(folder.appending(path: "\(name).png")), let real = load(folder.appending(path: "\(name)-real.png")) {
                let (a, b) = (words(still), words(real))
                let missing = b.filter { a[$0.key] == nil }.sorted { $0.value < $1.value }.map { "\($0.key)@\($0.value)" }
                let extra = a.filter { b[$0.key] == nil }.sorted { $0.value < $1.value }.map { "\($0.key)@\($0.value)" }
                let (x, y) = (cells(still), cells(real))
                var off: [Int: Int] = [:]
                for row in Int(statusBar * Double(rows)) + 1..<rows {
                    for column in 0..<columns {
                        let at = (row * columns + column) * 4
                        if (0..<3).contains(where: { abs(Int(x[at + $0]) - Int(y[at + $0])) > 20 }) { off[row * 100 / rows, default: 0] += 1 }
                    }
                }
                let share = off.values.reduce(0, +) * 100 / (columns * (rows - 4))
                let bands = off.sorted { $0.key < $1.key }.filter { $0.value >= 3 }.map { "\($0.key)%×\($0.value)" }.joined(separator: " ")
                let (p, q) = (cells(still, 100, 218), cells(real, 100, 218))
                let fine = stride(from: 100 * 17 * 4, to: p.count, by: 4).count { at in (0..<3).contains { abs(Int(p[at + $0]) - Int(q[at + $0])) > 16 } }
                line = "\(name): fine \(fine * 1000 / (100 * 201))‰, \(b.count) words, \(missing.count) missing, \(extra.count) extra, \(share)% of the screen differs"
                if !bands.isEmpty { line += " [\(bands)]" }
                if share > 3 {
                    line += "\n    display: " + b.sorted { $0.value < $1.value }.map { "\($0.key)@\($0.value)" }.joined(separator: " ")
                    line += "\n    still: " + a.sorted { $0.value < $1.value }.map { "\($0.key)@\($0.value)" }.joined(separator: " ")
                }
                if !missing.isEmpty { line += "\n    only on the display: " + missing.prefix(25).joined(separator: " ") }
                if !extra.isEmpty { line += "\n    only in the still: " + extra.prefix(25).joined(separator: " ") }
                // Reading glass and small type isn't exact, so a few words either way say nothing.
                if missing.count > max(3, b.count / 5) {
                    line = "::warning::\(name).png lacks words its real shot shows, see the log\n" + line
                }
            } else {
                line = "::warning::\(name) has a real shot but no still"
            }
            lock.withLock { lines[name] = line }
        }
        for name in names { print(lines[name] ?? name) }
    }
}
