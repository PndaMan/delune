import SwiftUI

/// The one main action of a screen, pinned above the bottom edge on glass ("Import", "Get 12 albums").
struct StickyActionButton: View {
    var title: String
    var systemImage: String?
    var isEnabled = true
    var isWorking = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: Spacing.xs) {
                if isWorking {
                    ProgressView().tint(.onBrand)
                } else if let systemImage {
                    Image(systemName: systemImage)
                }
                Text(title)
            }
            .font(.plex(size: 17, weight: .semibold, relativeTo: .headline))
            .frame(maxWidth: .infinity)
            .padding(.vertical, 6)
        }
        .buttonStyle(.glassProminent)
        .controlSize(.large)
        .disabled(!isEnabled || isWorking)
        .sensoryFeedback(.impact(weight: .light), trigger: isWorking) { _, working in working }
    }
}

extension View {
    /// Pins a main action to the bottom, above the tab bar, with the content scrolling under it.
    func stickyAction(
        _ title: String, systemImage: String? = nil, isEnabled: Bool = true, isWorking: Bool = false,
        action: @escaping () -> Void
    ) -> some View {
        safeAreaInset(edge: .bottom, spacing: 0) {
            StickyActionButton(title: title, systemImage: systemImage, isEnabled: isEnabled, isWorking: isWorking, action: action)
                .padding(.horizontal, Spacing.page)
                .padding(.bottom, Spacing.xs)
        }
    }
}

#Preview {
    List {
        ForEach(DemoCatalogue.punisher.tracks, id: \.self) { FlatRow($0).flatListRow() }
    }
    .flatList()
    .stickyAction("Import", systemImage: "tray.and.arrow.down") {}
}
