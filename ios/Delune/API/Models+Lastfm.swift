import Foundation

// Last.fm scrobbling (server: crates/delune-server/src/lastfm, web: lastfm-link.tsx).

struct LastfmAccount: Decodable, Sendable, Equatable {
    /// False when the server has no Last.fm key: Last.fm stays hidden.
    var enabled: Bool
    var username: String?
}

struct LastfmConnect: Decodable, Sendable, Equatable {
    var url: URL
    var state: String
}

private struct StateBody: Encodable, Sendable { var state: String }

extension DeluneAPI {
    func lastfm() async throws -> LastfmAccount { try await get("/session/lastfm") }

    /// Start linking: open `url`, approve delune there, then `finishLastfm(state)`.
    func connectLastfm() async throws -> LastfmConnect { try await send("POST", "/session/lastfm/connect") }

    /// Linked once Last.fm says it's approved; until then `username` is nil.
    func finishLastfm(_ state: String) async throws -> LastfmAccount {
        try await send("POST", "/session/lastfm/finish", body: StateBody(state: state))
    }

    func disconnectLastfm() async throws -> LastfmAccount { try await send("DELETE", "/session/lastfm") }
}
