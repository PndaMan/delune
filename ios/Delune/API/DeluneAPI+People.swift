import Foundation

// People (`/api/v1/users`), the server's addresses (`/api/v1/settings/server`). Passwords sent here
// go straight to Navidrome; the app never logs or keeps them.

private struct RoleUpdate: Encodable, Sendable { var role: Role }
private struct QuotaUpdate: Encodable, Sendable { var quota: Quota }
private struct AdminUpdate: Encodable, Sendable { var admin: Bool }

extension DeluneAPI {
    func setRole(_ username: String, _ role: Role) async throws -> People {
        try await send("PUT", "/users/\(username.pathEscaped)/role", body: RoleUpdate(role: role))
    }

    func setQuota(_ username: String, _ quota: Quota) async throws -> People {
        try await send("PUT", "/users/\(username.pathEscaped)/quota", body: QuotaUpdate(quota: quota))
    }

    func setNavidromeAdmin(_ username: String, _ admin: Bool) async throws -> People {
        try await send("PUT", "/users/\(username.pathEscaped)/navidrome-admin", body: AdminUpdate(admin: admin))
    }

    func removePerson(_ username: String) async throws -> People {
        try await send("DELETE", "/users/\(username.pathEscaped)")
    }

    func setMemberDefaults(_ update: MemberDefaultsUpdate) async throws -> MemberDefaults {
        try await send("PUT", "/users/defaults", body: update)
    }

    /// Makes a Navidrome account. Navidrome admins only.
    func invite(_ invite: Invite) async throws -> People {
        try await send("POST", "/users", body: invite)
    }

    /// A new Navidrome password for someone; nil lets the server make one up.
    func resetPassword(_ username: String, password: String?) async throws -> NewPassword {
        try await send("POST", "/users/\(username.pathEscaped)/password", body: PasswordReset(password: password))
    }

    func serverAddresses() async throws -> ServerAddresses { try await get("/settings/server") }

    func setServerAddresses(_ update: ServerAddressesUpdate) async throws -> ServerAddresses {
        try await send("PUT", "/settings/server", body: update)
    }
}
