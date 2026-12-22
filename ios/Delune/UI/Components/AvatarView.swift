import SwiftUI

/// A person: their profile picture, or their initial on a tinted circle. An optional status dot
/// sits bottom-right (the avatar in the top bar shows Soulseek's state with it).
struct AvatarView: View {
    var username: String
    /// `Me.avatar`: changes when the picture does; nil when there's none.
    var version: Int?
    var size: CGFloat = 36
    var status: Color?

    @Environment(AppModel.self) private var app

    var body: some View {
        ZStack {
            Circle().fill(.brand.opacity(0.2))
            Text(username.prefix(1).uppercased())
                .font(.plex(size: size * 0.42, weight: .semibold, relativeTo: .body)) // type-scale: fixed
                .foregroundStyle(.brand)
            if let address = app.client?.avatarAddress(for: username, version: version) {
                RemoteImage(address: address, maxPixels: size * 3, cornerRadius: size / 2)
            }
        }
        .frame(width: size, height: size)
        .clipShape(Circle())
        .overlay(alignment: .bottomTrailing) {
            if let status {
                Circle()
                    .fill(status)
                    .frame(width: size * 0.33, height: size * 0.33)
                    .overlay(Circle().stroke(.ground, lineWidth: 2.5))
                    .offset(x: 2, y: 2)
            }
        }
        .accessibilityHidden(true)
    }
}

/// An unread marker: a small accent dot.
struct UnreadDot: View {
    var size: CGFloat = 8
    var body: some View {
        Circle().fill(.brand).frame(width: size, height: size).accessibilityHidden(true)
    }
}

#Preview {
    HStack(spacing: Spacing.l) {
        AvatarView(username: "aidan", status: .statusGood)
        AvatarView(username: "maya", size: 48)
        AvatarView(username: "sam", size: 48, status: .statusWait)
        UnreadDot()
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .nightSky()
    .environment(AppModel.shared)
}
