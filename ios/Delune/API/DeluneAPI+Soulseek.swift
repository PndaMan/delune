import Foundation

// The Soulseek tab (admins): people, chat, rooms, uploads. Status, stats, favourites, the chat
// overview, a user's profile and live uploads are in DeluneAPI.swift.

extension DeluneAPI {
    // MARK: People

    /// Star someone: delune keeps their shares to hand. Returns the whole list.
    func addFavourite(_ username: String) async throws -> [FavouriteUser] {
        try await send("PUT", "/soulseek/favourites/\(username.pathEscaped)")
    }

    func removeFavourite(_ username: String) async throws -> [FavouriteUser] {
        try await send("DELETE", "/soulseek/favourites/\(username.pathEscaped)")
    }

    /// Everything someone shares. Slow for big libraries: the server allows up to a minute.
    func shares(of username: String) async throws -> ShareTree {
        let (_, data) = try await exchange(
            "GET", "/soulseek/users/\(username.pathEscaped)/shares", query: [], body: nil, slow: true)
        do { return try APIClient.decoder.decode(ShareTree.self, from: data) } catch { throw APIError.from(error) }
    }

    /// One shared folder, as a copy that can be downloaded.
    func folder(of username: String, path: String) async throws -> Candidate {
        let (_, data) = try await exchange(
            "GET", "/soulseek/users/\(username.pathEscaped)/folder", query: [URLQueryItem(name: "path", value: path)],
            body: nil, slow: true)
        do { return try APIClient.decoder.decode(Candidate.self, from: data) } catch { throw APIError.from(error) }
    }

    /// Their profile picture, when `SoulseekProfile.hasPicture`.
    func soulseekPictureAddress(for username: String) -> String {
        "/api/v1/soulseek/users/\(username.pathEscaped)/picture"
    }

    // MARK: Chat

    /// A private conversation, oldest first. Reading it marks it read.
    func conversation(with username: String) async throws -> [ChatMessage] {
        try await get("/soulseek/chat/users/\(username.pathEscaped)")
    }

    func sendMessage(_ text: String, to username: String) async throws -> ChatMessage {
        try await send("POST", "/soulseek/chat/users/\(username.pathEscaped)", body: ChatText(text: text))
    }

    /// Forget a conversation here (they keep their side).
    func forgetConversation(with username: String) async throws {
        try await call("DELETE", "/soulseek/chat/users/\(username.pathEscaped)")
    }

    /// Ask the Soulseek server for a fresh room list; it arrives through the chat events.
    func refreshRooms() async throws { try await call("POST", "/soulseek/chat/rooms") }

    /// A room's people and messages. Reading it marks it read.
    func room(_ name: String) async throws -> ChatRoom { try await get("/soulseek/chat/rooms/\(name.pathEscaped)") }

    func joinRoom(_ name: String) async throws { try await call("PUT", "/soulseek/chat/rooms/\(name.pathEscaped)") }

    func leaveRoom(_ name: String) async throws { try await call("DELETE", "/soulseek/chat/rooms/\(name.pathEscaped)") }

    /// Say something in a room; it comes back through the chat events.
    func say(_ text: String, in room: String) async throws {
        try await call("POST", "/soulseek/chat/rooms/\(room.pathEscaped)/messages", body: ChatText(text: text))
    }

    /// `GET /api/v1/soulseek/chat/events`: new messages and room changes as they happen.
    /// Throws `APIError.server(status: 403, ...)` for people who can't use chat.
    func chatEvents() -> AsyncThrowingStream<ChatUpdate, any Error> {
        // Keep-alive comments arrive every 15 s.
        let raw = eventStream("/soulseek/chat/events", query: [], timeout: 60)
        return AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    for try await data in raw {
                        if let update = try? APIClient.decoder.decode(ChatUpdate.self, from: Data(data.utf8)) {
                            continuation.yield(update)
                        }
                    }
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    // MARK: Uploads and sharing

    func transferHistory(_ period: HistoryPeriod) async throws -> TransferHistory {
        try await get("/soulseek/uploads/history", query: [URLQueryItem(name: "period", value: period.rawValue)])
    }

    func cancelUpload(_ id: Int64) async throws { try await call("DELETE", "/soulseek/uploads/\(id)") }

    func sharingSummary() async throws -> SharingSummary { try await get("/sharing") }

    /// Stop someone downloading from us: adds them to the sharing settings' `banned` list. Reads
    /// and writes the settings as raw JSON so fields this app doesn't model are kept.
    func block(_ username: String) async throws {
        let (_, data) = try await exchange("GET", "/sharing", query: [], body: nil, slow: false)
        guard let status = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              var settings = status["settings"] as? [String: Any]
        else { throw APIError.decoding("sharing") }
        var banned = settings["banned"] as? [String] ?? []
        guard !banned.contains(where: { $0.caseInsensitiveCompare(username) == .orderedSame }) else { return }
        banned.append(username)
        settings["banned"] = banned
        let body = try JSONSerialization.data(withJSONObject: settings)
        _ = try await exchange("PUT", "/sharing", query: [], body: body, slow: false)
    }
}
