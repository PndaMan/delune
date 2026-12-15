import AVFoundation
import SwiftUI
import VisionKit

/// First launch: scan the server's QR code, or type its address.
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

    enum CameraState { case unknown, ready, unavailable }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    Text("Connect to delune")
                        .font(.largeTitle.bold())
                        .padding(.top, 8)

                    scanner
                        .frame(maxWidth: .infinity)
                        .aspectRatio(1, contentMode: .fit)
                        .clipShape(RoundedRectangle(cornerRadius: 28, style: .continuous))

                    if let notice = app.pairingNotice ?? problem {
                        Text(notice)
                            .font(.subheadline)
                            .foregroundStyle(problem == nil ? Color.secondary : Color.red)
                            .transition(.opacity)
                    }

                    HStack(spacing: 10) {
                        TextField("http://server:7474", text: $address)
                            .textContentType(.URL)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.go)
                            .focused($typing)
                            .onSubmit { connect(address) }
                            .padding(.horizontal, 14)
                            .frame(height: 50)
                            .background(.quaternary, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
                        PasteButton(payloadType: String.self) { strings in
                            if let first = strings.first {
                                address = first
                                connect(first)
                            }
                        }
                        .labelStyle(.iconOnly)
                        .buttonBorderShape(.roundedRectangle(radius: 14))
                    }

                    Button {
                        connect(address)
                    } label: {
                        Group {
                            if working {
                                ProgressView()
                            } else {
                                Text("Connect")
                            }
                        }
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .frame(height: 50)
                    }
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(.roundedRectangle(radius: 14))
                    .disabled(working || address.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 32)
            }
            .scrollDismissesKeyboard(.interactively)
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
                if working {
                    Rectangle().fill(.black.opacity(0.4))
                    ProgressView().tint(.white).controlSize(.large)
                }
            }
        case .unknown:
            Rectangle().fill(.quaternary)
        case .unavailable:
            ZStack {
                Rectangle().fill(.quaternary)
                Image(systemName: "qrcode.viewfinder")
                    .font(.system(size: 64, weight: .light))
                    .foregroundStyle(.tertiary)
            }
        }
    }

    private func prepareCamera() async {
        guard DataScannerViewController.isSupported else { camera = .unavailable; return }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: camera = .ready
        case .notDetermined:
            camera = await AVCaptureDevice.requestAccess(for: .video) ? .ready : .unavailable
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
                problem = error.localizedDescription
                lastScan = nil
            }
        }
    }
}
