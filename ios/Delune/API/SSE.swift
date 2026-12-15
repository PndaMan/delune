import Foundation

/// Server-Sent Events, line by line. Pure so it can be tested: feed it each line (without its
/// newline) and it hands back an event's data once the blank line that ends the event arrives.
/// Comments (`:` lines, which axum sends as keep-alives) and other fields are ignored.
struct SSEParser: Sendable {
    private var data: [String] = []

    mutating func feed(_ rawLine: String) -> String? {
        let line = rawLine.hasSuffix("\r") ? String(rawLine.dropLast()) : rawLine
        if line.isEmpty {
            defer { data = [] }
            return data.isEmpty ? nil : data.joined(separator: "\n")
        }
        if line.hasPrefix("data:") {
            var value = line.dropFirst(5)
            if value.first == " " { value = value.dropFirst() }
            data.append(String(value))
        }
        return nil
    }

    /// Splits a byte stream into lines. `AsyncBytes.lines` drops blank lines, which are what end
    /// an event, so lines are split here by hand.
    static func read(
        _ bytes: URLSession.AsyncBytes,
        onEvent: (String) -> Void
    ) async throws {
        var parser = SSEParser()
        var buffer: [UInt8] = []
        buffer.reserveCapacity(4096)
        for try await byte in bytes {
            if byte == 0x0A {
                let line = String(decoding: buffer, as: UTF8.self)
                buffer.removeAll(keepingCapacity: true)
                if let event = parser.feed(line) { onEvent(event) }
            } else {
                buffer.append(byte)
            }
        }
        if !buffer.isEmpty, let event = parser.feed(String(decoding: buffer, as: UTF8.self)) { onEvent(event) }
        if let event = parser.feed("") { onEvent(event) }
    }
}
