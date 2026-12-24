import Foundation
#if canImport(Security)
    import Security

/// Generic-password items for this app only. Readable after the first unlock (so background
/// refresh can poll), never synced or restored to another device.
enum Keychain {
    private static let service = "com.pndaman.delune"

    static func string(_ account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let data = item as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    @discardableResult
    static func set(_ value: String?, for account: String) -> Bool {
        let match: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(match as CFDictionary)
        guard let value else { return true }
        var add = match
        add[kSecValueData as String] = Data(value.utf8)
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(add as CFDictionary, nil) == errSecSuccess
    }
}
#endif

/// What the app remembers. The server address is not a secret (UserDefaults); the token and the
/// optional saved password are (Keychain).
enum Store {
    private static let serverKey = "server"
    private static let usernameKey = "username"

    static var server: URL? {
        get {
            #if DEBUG
            if let server = LaunchPairing.server { return server }
            #endif
            return UserDefaults.standard.string(forKey: serverKey).flatMap(URL.init(string:))
        }
        set { UserDefaults.standard.set(newValue?.absoluteString, forKey: serverKey) }
    }

    static var username: String? {
        get { UserDefaults.standard.string(forKey: usernameKey) }
        set { UserDefaults.standard.set(newValue, forKey: usernameKey) }
    }

    /// Signed in with a one-time pairing code rather than a password: when the session ends,
    /// pair again instead of showing Navidrome sign-in.
    static var pairedWithCode: Bool {
        get { UserDefaults.standard.bool(forKey: "pairedWithCode") }
        set { UserDefaults.standard.set(newValue, forKey: "pairedWithCode") }
    }

    static var token: String? {
        get {
            #if DEBUG
            if LaunchPairing.server != nil { return LaunchPairing.token }
            #endif
            return Keychain.string("token")
        }
        set { Keychain.set(newValue, for: "token") }
    }

    /// Only kept when the person chose to stay signed in, for silent re-sign-in.
    static var password: String? {
        get { Keychain.string("password") }
        set { Keychain.set(newValue, for: "password") }
    }

    /// The client background work uses, from whatever is saved.
    static var client: APIClient? {
        server.map { APIClient(base: $0, token: token) }
    }

    static func forget() {
        server = nil
        username = nil
        token = nil
        password = nil
        pairedWithCode = false
    }
}
