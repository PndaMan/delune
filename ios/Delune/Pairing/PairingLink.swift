import Foundation

/// What a QR code, a tapped `delune://` link or a pasted address says about where the server is.
enum PairingLink {
    /// delune's usual port.
    static let port = 7474

    /// The server address a pairing input names, or nil when it names none. Accepts
    /// `delune://pair?server=<url-encoded base>&code=K7QF-2MXP`, `delune://connect?server=<base>`,
    /// `http(s)://…` and bare hosts.
    static func server(from input: String) -> String? {
        let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return nil }
        if text.lowercased().hasPrefix("delune:") {
            guard let components = URLComponents(string: text),
                  let action = action(components), action == "pair" || action == "connect",
                  let server = components.queryItems?.first(where: { $0.name == "server" })?.value?
                      .trimmingCharacters(in: .whitespacesAndNewlines),
                  !server.isEmpty
            else { return nil }
            return server
        }
        if text.contains(" ") { return nil }
        return text
    }

    /// The one-time pairing code in a `delune://pair` link, if there is one.
    static func code(from input: String) -> String? {
        let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.lowercased().hasPrefix("delune:"), let components = URLComponents(string: text),
              action(components) == "pair",
              let code = components.queryItems?.first(where: { $0.name == "code" })?.value?
                  .trimmingCharacters(in: .whitespacesAndNewlines),
              !code.isEmpty
        else { return nil }
        return code.uppercased()
    }

    /// Whether this is a pairing link at all (as opposed to `delune://open/...`).
    static func isPairingLink(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "delune", let components = URLComponents(url: url, resolvingAgainstBaseURL: false)
        else { return false }
        let action = action(components)
        return action == "pair" || action == "connect"
    }

    /// `delune://pair?...` has host "pair"; `delune:pair?...` has path "pair".
    private static func action(_ components: URLComponents) -> String? {
        if let host = components.host, !host.isEmpty { return host.lowercased() }
        let path = components.path.trimmingCharacters(in: CharacterSet(charactersIn: "/")).lowercased()
        return path.split(separator: "/").first.map(String.init)
    }

    /// Addresses to try, in order: exactly what was given, then delune's port on that host, then
    /// behind a reverse proxy at `/delune`. Mirrors the TUI (crates/delune-tui/src/connect.rs).
    static func candidates(_ input: String) -> [URL] {
        guard let given = server(from: input) else { return [] }
        var trimmed = given
        while trimmed.hasSuffix("/") { trimmed.removeLast() }
        let withScheme = trimmed.contains("://") ? trimmed : "http://\(trimmed)"
        guard var components = URLComponents(string: withScheme),
              let scheme = components.scheme?.lowercased(), scheme == "http" || scheme == "https",
              let host = components.host, !host.isEmpty
        else { return [] }
        components.query = nil
        components.fragment = nil
        // A pasted web-UI or API address: keep only what comes before `/api/`.
        if let range = components.path.range(of: "/api/") {
            components.path = String(components.path[..<range.lowerBound])
        }
        while components.path.hasSuffix("/") { components.path.removeLast() }

        let hostPart = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
        var found: [String] = []
        if let exact = components.url?.absoluteString { found.append(exact) }
        found.append("\(scheme)://\(hostPart):\(port)")
        found.append("\(scheme)://\(hostPart)/delune")
        // Asked for https: never fall back to plain http.
        if scheme == "http" { found.append("https://\(hostPart)/delune") }

        var seen = Set<String>()
        return found.filter { seen.insert($0).inserted }.compactMap(URL.init(string:))
    }

    /// A `delune://connect` link for a server, as a QR code would carry it.
    static func link(for server: URL) -> URL? {
        var components = URLComponents()
        components.scheme = "delune"
        components.host = "connect"
        components.queryItems = [URLQueryItem(name: "server", value: server.absoluteString)]
        // Percent-encode the server's own reserved characters so it reads back whole.
        components.percentEncodedQuery = components.percentEncodedQuery?
            .replacingOccurrences(of: "&", with: "%26").replacingOccurrences(of: "+", with: "%2B")
        return components.url
    }
}
