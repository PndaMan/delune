import Foundation

/// A list from the server where one item this app can't read is left out, instead of failing the
/// whole list (and the screen with it). A missing list reads as empty.
@propertyWrapper
struct Lossy<Element> {
    var wrappedValue: [Element]

    init(wrappedValue: [Element]) {
        self.wrappedValue = wrappedValue
    }
}

extension Lossy: Sendable where Element: Sendable {}
extension Lossy: Equatable where Element: Equatable {}
extension Lossy: Hashable where Element: Hashable {}

extension Lossy: Decodable where Element: Decodable {
    init(from decoder: any Decoder) throws {
        var items = try decoder.unkeyedContainer()
        var kept: [Element] = []
        while !items.isAtEnd {
            if let item = try? items.decode(Element.self) {
                kept.append(item)
            } else {
                // Step over the one that didn't read.
                _ = try? items.decode(Skipped.self)
            }
        }
        wrappedValue = kept
    }
}

extension Lossy: Encodable where Element: Encodable {
    func encode(to encoder: any Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(wrappedValue)
    }
}

/// Reads any JSON value and keeps nothing.
private struct Skipped: Decodable {
    init(from decoder: any Decoder) throws {}
}

extension KeyedDecodingContainer {
    /// A list the server left out (or sent as null) reads as empty.
    func decode<Element: Decodable>(_ type: Lossy<Element>.Type, forKey key: Key) throws -> Lossy<Element> {
        try decodeIfPresent(type, forKey: key) ?? Lossy(wrappedValue: [])
    }
}
