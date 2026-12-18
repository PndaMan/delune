import Foundation

private struct AvatarVersion: Decodable, Sendable { var avatar: Int }

// MARK: - Profile picture

extension DeluneAPI {
    /// `PUT /api/v1/session/avatar` with the picture's bytes (the server checks they're an image).
    /// Returns the new `Me.avatar` version.
    func setAvatar(_ jpeg: Data) async throws -> Int {
        let (_, data) = try await exchange("PUT", "/session/avatar", query: [], body: jpeg, slow: false)
        do { return try APIClient.decoder.decode(AvatarVersion.self, from: data).avatar } catch { throw APIError.from(error) }
    }

    func removeAvatar() async throws {
        try await call("DELETE", "/session/avatar")
    }
}
