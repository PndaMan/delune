import Foundation
import Network
import Observation

/// Keeps the app connected: watches the network, checks `/health` with backoff (1 s doubling to
/// 30 s), and holds the `/api/v1/events` stream open. Never alerts; the UI shows a quiet banner.
@MainActor
@Observable
final class ConnectionMonitor {
    enum State: Equatable {
        case connecting
        case online
        case offline
    }

    private(set) var state: State = .connecting
    /// The events stream is open, so polling can relax.
    private(set) var streamLive = false

    @ObservationIgnored weak var app: AppModel?
    @ObservationIgnored private var pathMonitor: NWPathMonitor?
    @ObservationIgnored private var probeTask: Task<Void, Never>?
    @ObservationIgnored private var streamTask: Task<Void, Never>?
    @ObservationIgnored private var hasNetwork = true
    @ObservationIgnored private var running = false

    /// Shown once a connection attempt has actually failed, not while the first one is under way.
    var showsBanner: Bool { state == .offline }

    nonisolated static func backoff(attempt: Int) -> Double {
        min(30, pow(2, Double(max(0, attempt))))
    }

    func start() {
        running = true
        if pathMonitor == nil {
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { @Sendable path in
                let satisfied = path.status == .satisfied
                Task { @MainActor in self.networkChanged(satisfied) }
            }
            monitor.start(queue: DispatchQueue(label: "com.pndaman.delune.path"))
            pathMonitor = monitor
        }
        reconnect()
    }

    func stop() {
        running = false
        probeTask?.cancel()
        streamTask?.cancel()
        probeTask = nil
        streamTask = nil
        streamLive = false
        pathMonitor?.cancel()
        pathMonitor = nil
    }

    private func networkChanged(_ satisfied: Bool) {
        let regained = satisfied && !hasNetwork
        hasNetwork = satisfied
        if !satisfied {
            state = .offline
            streamTask?.cancel()
            streamLive = false
        } else if regained {
            reconnect()
        }
    }

    /// Check the server now and (re)open the events stream, backing off while it doesn't answer.
    func reconnect() {
        guard running else { return }
        probeTask?.cancel()
        streamTask?.cancel()
        streamLive = false
        probeTask = Task { [weak self] in
            var attempt = 0
            while !Task.isCancelled {
                guard let self, let client = self.app?.client else { return }
                if (try? await client.health()) != nil {
                    if Task.isCancelled { return }
                    self.state = .online
                    self.openStream()
                    self.app?.refreshAll()
                    return
                }
                if Task.isCancelled { return }
                self.state = .offline
                try? await Task.sleep(for: .seconds(Self.backoff(attempt: attempt)))
                attempt += 1
            }
        }
    }

    private func openStream() {
        streamTask?.cancel()
        guard let client = app?.client else { return }
        streamTask = Task { [weak self] in
            let opened = Date()
            do {
                for try await topic in client.events() {
                    guard let self else { return }
                    self.streamLive = true
                    self.app?.handle(topic: topic)
                }
            } catch APIError.unauthorized {
                self?.streamLive = false
                await self?.app?.handleUnauthorized()
                return
            } catch {}
            guard let self, !Task.isCancelled else { return }
            self.streamLive = false
            // Closed by the server or the network. If it had been up a while, reconnect straight
            // away; if it died at once, let the health check's backoff pace the retries.
            if Date().timeIntervalSince(opened) > 10 {
                self.reconnect()
            } else {
                try? await Task.sleep(for: .seconds(5))
                if !Task.isCancelled { self.reconnect() }
            }
        }
        // The stream sends nothing until something changes; count it live once it's open.
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard let self, self.streamTask != nil, self.state == .online else { return }
            self.streamLive = true
        }
    }
}
