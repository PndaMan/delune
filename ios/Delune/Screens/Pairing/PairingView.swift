import AVFoundation
import SwiftUI
import VisionKit

/// First launch: scan the server's QR code, or type its address. The scanner is the screen;
/// the address field is the fallback, with one button that's Paste until there's something to connect to.
struct PairingView: View {
    @Environment(AppModel.self) private var app
    @Environment(Router.self) private var router

    @State private var address = ""
    @State private var working = false
    @State private var problem: String?
    @State private var camera: CameraState = .unknown
    /// The last payload acted on, so one QR in view isn't tried over and over.
    @State private var lastScan: String?
    @FocusState private var typing: Bool

    /// `denied`: there is a camera, and it's turned off for delune in Settings.
    enum CameraState { case unknown, ready, unavailable, denied }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 0) {
                    HStack(spacing: Spacing.s) {
                        MoonView.tonight(size: 36, glow: true, minimum: 0.3)
                        Text("Connect to delune")
                            .plexStyle(.title)
                            .foregroundStyle(.ink)
                    }
                    .padding(.top, Spacing.m)
                    Text("Scan the code from Pair a phone on the web")
                        .font(.plex(.body))
                        .foregroundStyle(.inkSecondary)
                        .multilineTextAlignment(.center)
                        .padding(.top, Spacing.xxs)
                        .padding(.bottom, Spacing.group)

                    scanner
                        .frame(maxWidth: .infinity)
                        .aspectRatio(1, contentMode: .fit)
                        .clipShape(RoundedRectangle(cornerRadius: 32, style: .continuous))
                        .overlay(
                            RoundedRectangle(cornerRadius: 32, style: .continuous)
                                .strokeBorder(Color.hairline, lineWidth: 1)
                        )

                    if let notice = app.pairingNotice ?? problem {
                        Label(notice, systemImage: problem == nil ? "info.circle" : "exclamationmark.circle")
                            .font(.plex(.detail))
                            .foregroundStyle(problem == nil ? Color.inkSecondary : .danger)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.top, Spacing.m)
                            .transition(.opacity)
                    }

                    HStack(spacing: Spacing.xs) {
                        TextField("Server address", text: $address)
                            .textContentType(.URL)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.go)
                            .focused($typing)
                            .onSubmit { connect(address) }
                            .deluneField(focused: typing)
                        if working || !address.trimmingCharacters(in: .whitespaces).isEmpty {
                            Button {
                                connect(address)
                            } label: {
                                Group {
                                    if working { InlineSpinner(tint: .onBrand) } else { Image(systemName: "arrow.right") }
                                }
                                .font(.glyph(.headline, weight: .semibold))
                                .frame(width: 24, height: 24)
                            }
                            .buttonStyle(.glassProminent)
                            .buttonBorderShape(.circle)
                            .tint(.brand)
                            .controlSize(.large)
                            .disabled(working)
                            .accessibilityLabel("Connect")
                            .transition(.scale.combined(with: .opacity))
                        } else {
                            PasteButton(payloadType: String.self) { strings in
                                if let first = strings.first {
                                    address = first
                                    connect(first)
                                }
                            }
                            .labelStyle(.iconOnly)
                            .buttonBorderShape(.circle)
                            .tint(.surface)
                            .hitTarget()
                        }
                    }
                    .padding(.top, Spacing.group)
                    .animation(.smooth(duration: 0.2), value: address.isEmpty)
                }
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, Spacing.end)
                .frame(maxWidth: 480)
                .frame(maxWidth: .infinity)
            }
            .scrollDismissesKeyboard(.interactively)
            .nightSky()
            .toolbar {
                if app.canCancelPairing {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { app.cancelPairing() }
                    }
                }
            }
            .animation(.smooth, value: problem)
        }
        .task { await prepareCamera() }
        .onAppear(perform: takePending)
        .onChange(of: router.pendingServer) { _, _ in takePending() }
    }

    @ViewBuilder
    private var scanner: some View {
        switch camera {
        case .ready:
            ZStack {
                QRScanner(isActive: !working && !typing) { payload in scanned(payload) }
                ScannerFrame()
                if working {
                    Rectangle().fill(.black.opacity(0.45))
                    InlineSpinner(.large, tint: .white)
                }
            }
        case .unknown:
            Rectangle().fill(Color.surface.opacity(0.6))
        case .unavailable, .denied:
            ZStack {
                Rectangle().fill(Color.surface.opacity(0.6))
                ScannerFrame().opacity(0.5)
                VStack(spacing: Spacing.s) {
                    Image(systemName: "qrcode.viewfinder")
                        .font(.glyph(.hero, weight: .light))
                        .imageScale(.large)
                        .foregroundStyle(.inkTertiary)
                    if camera == .denied, let settings = URL(string: UIApplication.openSettingsURLString) {
                        // Only the fix: the camera is there, just not allowed (Apple's own apps).
                        Link("Allow the camera", destination: settings)
                            .font(.plex(.bodyMedium))
                            .buttonStyle(.glass)
                            .padding(.top, Spacing.xs)
                    } else if !DemoMode.isOn {
                        Text("No camera here")
                            .font(.plex(.detail))
                            .foregroundStyle(.inkSecondary)
                    }
                }
            }
        }
    }

    private func prepareCamera() async {
        guard DataScannerViewController.isSupported else { camera = .unavailable; return }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: camera = .ready
        case .notDetermined:
            camera = await AVCaptureDevice.requestAccess(for: .video) ? .ready : .denied
        case .denied: camera = .denied
        default: camera = .unavailable
        }
    }

    private func takePending() {
        guard let pending = router.pendingServer else { return }
        router.pendingServer = nil
        address = PairingLink.server(from: pending) ?? pending
        connect(pending)
    }

    private func scanned(_ payload: String) {
        guard !working, payload != lastScan, PairingLink.server(from: payload) != nil else { return }
        lastScan = payload
        address = PairingLink.server(from: payload) ?? payload
        connect(payload)
    }

    private func connect(_ input: String) {
        let candidates = PairingLink.candidates(input)
        guard !candidates.isEmpty else {
            problem = "That isn't a server address."
            return
        }
        let code = PairingLink.code(from: input)
        typing = false
        working = true
        problem = nil
        Task {
            defer { working = false }
            var found: URL?
            for candidate in candidates {
                if let answer = await APIClient.probe(candidate) {
                    found = answer.0
                    break
                }
            }
            guard let base = found else {
                Haptics.error()
                problem = "No delune server answered there."
                lastScan = nil
                return
            }
            guard let code else {
                await app.paired(with: base)
                return
            }
            do {
                try await app.pair(with: base, code: code)
            } catch let error as APIError {
                Haptics.error()
                switch error.code {
                case "pair-code-invalid": problem = "That code expired, make a new one."
                case "too-many-attempts": problem = "Too many tries. Wait a minute, then scan again."
                default: problem = error.localizedDescription
                }
                lastScan = nil
            } catch {
                Haptics.error()
                problem = APIError.message(error)
                lastScan = nil
            }
        }
    }
}

/// Four soft corners marking where the code goes.
private struct ScannerFrame: View {
    var body: some View {
        GeometryReader { proxy in
            let side = min(proxy.size.width, proxy.size.height) * 0.62
            let arm = side * 0.18
            Path { path in
                let x0 = (proxy.size.width - side) / 2, y0 = (proxy.size.height - side) / 2
                let x1 = x0 + side, y1 = y0 + side
                path.move(to: CGPoint(x: x0, y: y0 + arm)); path.addLine(to: CGPoint(x: x0, y: y0)); path.addLine(to: CGPoint(x: x0 + arm, y: y0))
                path.move(to: CGPoint(x: x1 - arm, y: y0)); path.addLine(to: CGPoint(x: x1, y: y0)); path.addLine(to: CGPoint(x: x1, y: y0 + arm))
                path.move(to: CGPoint(x: x1, y: y1 - arm)); path.addLine(to: CGPoint(x: x1, y: y1)); path.addLine(to: CGPoint(x: x1 - arm, y: y1))
                path.move(to: CGPoint(x: x0 + arm, y: y1)); path.addLine(to: CGPoint(x: x0, y: y1)); path.addLine(to: CGPoint(x: x0, y: y1 - arm))
            }
            .stroke(Color.ink.opacity(0.85), style: StrokeStyle(lineWidth: 4, lineCap: .round, lineJoin: .round))
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
