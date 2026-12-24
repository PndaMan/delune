import Foundation
import Observation
#if canImport(Network)
    import Network
#endif

/// Keeps the app connected: watches the network, checks `/health` with backoff (1 s doubling to
/// 30 s), and holds the `/api/v1/events` stream open, reopening it with the same backoff when it
/// keeps dropping. Every reconnect refreshes what's on screen. Never alerts; the UI shows a quiet
/// banner.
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
    #if canImport(Network)
    @ObservationIgnored private var pathMonitor: NWPathMonitor?
    #endif
    @ObservationIgnored private var probeTask: Task<Void, Never>?
    @ObservationIgnored private var streamTask: Task<Void, Never>?
    @ObservationIgnored private var hasNetwork = true
    @ObservationIgnored private var running = false
    /// The stream is open: it hasn't ended since it was last opened.
    @ObservationIgnored private var streamOpen = false
    /// Streams in a row that ended within seconds of opening, for backing off.
    @ObservationIgnored private var quickDrops = 0

    /// Shown once a connection attempt has actually failed, not while the first one is under way.
    var showsBanner: Bool { state == .offline }

    nonisolated static func backoff(attempt: Int) -> Double {
        min(30, pow(2, Double(max(0, attempt))))
    }

    func start() {
        // Back from a glance at Control Center: the stream is still up, so keep it.
        if running, streamOpen, state == .online {
            app?.refreshAll()
            return
        }
        running = true
        #if canImport(Network)
        if pathMonitor == nil {
            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { @Sendable path in
                let satisfied = path.status == .satisfied
                Task { @MainActor in self.networkChanged(satisfied) }
            }
            monitor.start(queue: DispatchQueue(label: "com.pndaman.delune.path"))
            pathMonitor = monitor
        }
        #endif
        reconnect()
    }

    func stop() {
        running = false
        probeTask?.cancel()
        streamTask?.cancel()
        probeTask = nil
        streamTask = nil
        streamLive = false
        streamOpen = false
        #if canImport(Network)
        pathMonitor?.cancel()
        pathMonitor = nil
        #endif
    }

    private func networkChanged(_ satisfied: Bool) {
        let regained = satisfied && !hasNetwork
        hasNetwork = satisfied
        if !satisfied {
            state = .offline
            streamTask?.cancel()
            streamLive = false
            streamOpen = false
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
        streamOpen = false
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
        streamOpen = true
        streamTask = Task { [weak self] in
            let opened = Date()
            do {
                for try await topic in client.events() {
                    guard let self else { return }
                    self.streamLive = true
                    self.quickDrops = 0
                    self.app?.handle(topic: topic)
                }
            } catch APIError.unauthorized {
                self?.streamLive = false
                self?.streamOpen = false
                await self?.app?.handleUnauthorized()
                return
            } catch {}
            guard let self, !Task.isCancelled else { return }
            self.streamLive = false
            self.streamOpen = false
            // Closed by the server or the network. If it had been up a while, reconnect straight
            // away; if it keeps dying at once, wait longer each time (1 s doubling to 30 s).
            if Date().timeIntervalSince(opened) > 10 {
                self.quickDrops = 0
            } else {
                let wait = Self.backoff(attempt: self.quickDrops)
                self.quickDrops += 1
                try? await Task.sleep(for: .seconds(wait))
                if Task.isCancelled { return }
            }
            self.reconnect()
        }
        // The stream sends nothing until something changes; count it live once it has stayed open.
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            guard let self, self.streamOpen, self.state == .online else { return }
            self.streamLive = true
        }
    }
}
