import Foundation
import Testing

@testable import Delune

/// Aidan asked twice (TestFlight, 17 and 19 December 2026) for one Clear and no Mark all read;
/// #179 brought Mark all read back in a ⋯ menu. Clear empties the inbox at once, asks nothing,
/// and offers Undo. (Serialized: they share `Toasts`.)
@MainActor
@Suite(.serialized) struct InboxClearTests {
    private static let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().appending(path: "Delune/Screens/Inbox")

    /// Every Inbox source file, as text.
    private static func sources() throws -> [String: String] {
        let names = try FileManager.default.contentsOfDirectory(atPath: folder.path).filter { $0.hasSuffix(".swift") }
        return try Dictionary(uniqueKeysWithValues: names.map {
            ($0, try String(contentsOf: folder.appending(path: $0), encoding: .utf8))
        })
    }

    @Test func noMarkAllReadAndClearAsksNothing() throws {
        let files = try Self.sources()
        #expect(files.count >= 3, "found the Inbox folder")
        for (name, text) in files {
            for banned in ["Mark all read", "markAllRead", "markRead(nil)", "MoreMenu", "confirmationDialog", ".alert("] {
                #expect(!text.contains(banned), "\(name) has \(banned)")
            }
        }
        let view = try #require(files["InboxView.swift"])
        #expect(view.contains(#"Button("Clear") { Task { await model.clear() } }"#), "one Clear in the bar")
    }

    private func model() async -> InboxModel {
        Toasts.shared.dismiss()
        let model = InboxModel(app: AppModel(client: DemoAPI(latency: .zero), me: DemoFixtures.me))
        await model.refresh()
        return model
    }

    @Test func clearEmptiesAtOnceWithUndo() async throws {
        let model = await model()
        let before = model.items
        #expect(!before.isEmpty && model.unread > 0)

        await model.clear()
        #expect(model.items.isEmpty, "gone at once, no question first")
        #expect(model.unread == 0)
        #expect(Toasts.shared.current?.message == "Cleared")
        #expect(Toasts.shared.current?.actionTitle == "Undo")

        Toasts.shared.tapAction()
        #expect(model.items == before, "Undo puts every one back")
        Toasts.shared.dismiss()
    }

    @Test func openingTheInboxMarksNothingRead() async throws {
        let model = await model()
        #expect(model.unread == DemoFixtures.inbox.unread)
    }
}
