import SwiftUI

extension ShapeStyle where Self == Color {
    /// Favourites' star (the web's yellow-400).
    static var star: Color { Tone(light: 0xA16207, dark: 0xFACC15).color }
}

extension Presence {
    var color: Color {
        switch self {
        case .online: .statusGood
        case .away: .statusWait
        case .offline, .unknown: .inkTertiary
        }
    }

    var label: String {
        switch self {
        case .online: "Online"
        case .away: "Away"
        case .offline: "Offline"
        case .unknown: "Unknown"
        }
    }
}

/// A Soulseek person: their picture when they have one, else their initial as a neutral monogram. Not
/// `AvatarView`, which shows delune accounts.
struct PeerAvatar: View {
    var username: String
    var size: CGFloat = 40
    var tint: Color = .inkSecondary
    /// Rounded square instead of a circle (the profile header).
    var cornerRadius: CGFloat?
    var picture: Bool = false
    var presence: Presence?

    @Environment(AppModel.self) private var app

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius ?? size / 2, style: .continuous)
        ZStack {
            shape.fill(tint.opacity(0.16))
            Text(initial)
                .font(.plex(size: size * 0.4, weight: .semibold, relativeTo: .body)) // type-scale: fixed
                .foregroundStyle(tint)
            if picture, let address = app.client?.soulseekPictureAddress(for: username) {
                RemoteImage(address: address, maxPixels: size * 3, cornerRadius: 0)
            }
        }
        .frame(width: size, height: size)
        .clipShape(shape)
        .overlay(alignment: .bottomTrailing) {
            if let presence {
                let dot = max(9, size * 0.2)
                Circle()
                    .fill(presence.color)
                    .frame(width: dot, height: dot)
                    .padding(max(2, dot * 0.2))
                    .background(Circle().fill(.ground))
                    .offset(x: dot * 0.2, y: dot * 0.2)
            }
        }
        .accessibilityHidden(true)
    }

    private var initial: String {
        let letter = username.first { $0.isLetter || $0.isNumber } ?? username.first ?? "?"
        return String(letter).uppercased()
    }
}

/// Star someone so delune keeps their shares to hand. Glass when it stands alone; a bare star in
/// rows. Starring pops the star and throws a few sparks.
struct FavouriteStar: View {
    var username: String
    var on: Bool
    var size: CGFloat = 44
    var bare = false
    var toggle: () -> Void

    @State private var bursts = 0

    var body: some View {
        Button {
            if !on { bursts += 1 }
            toggle()
        } label: {
            Image(systemName: on ? "star.fill" : "star")
                .font(.system(size: size * 0.42, weight: .semibold)) // type-scale: fixed
                .foregroundStyle(on ? Color.star : Color.inkSecondary)
                .symbolEffect(.bounce.up.byLayer, value: bursts)
                .contentTransition(.symbolEffect(.replace))
                .frame(width: size, height: size)
                .background { SparkBurst(trigger: bursts, distance: size * 0.62) }
                .contentShape(Circle())
        }
        .modifier(StarStyle(bare: bare, on: on))
        .accessibilityLabel(on ? "Remove \(username) from favourites" : "Add \(username) to favourites")
    }
}

private struct StarStyle: ViewModifier {
    var bare: Bool
    var on: Bool

    func body(content: Content) -> some View {
        if bare {
            content.buttonStyle(.plain)
        } else {
            content
                .buttonStyle(.plain)
                .glassEffect(on ? Glass.regular.tint(Color.star.opacity(0.18)).interactive() : Glass.regular.interactive(), in: .circle)
        }
    }
}

/// Six yellow sparks flying out of the star.
private struct SparkBurst: View {
    var trigger: Int
    var distance: CGFloat
    @State private var progress: CGFloat = 1

    var body: some View {
        ZStack {
            ForEach(0..<6, id: \.self) { i in
                let angle = Double(i) * .pi / 3 - .pi / 2
                Circle()
                    .fill(.star)
                    .frame(width: 6, height: 6)
                    .scaleEffect(1 - 0.7 * progress)
                    .offset(x: cos(angle) * distance * progress, y: sin(angle) * distance * progress)
                    .opacity(1 - Double(progress))
            }
        }
        .allowsHitTesting(false)
        .onChange(of: trigger) {
            progress = 0
            withAnimation(.easeOut(duration: 0.6)) { progress = 1 }
        }
    }
}

/// A quiet inline field on the night sky: the lookup, "Message someone", "Find or create a room".
struct SoulseekField: View {
    var placeholder: String
    @Binding var text: String
    var systemImage: String?
    var submit: () -> Void

    var body: some View {
        HStack(spacing: Spacing.xs) {
            if let systemImage {
                Image(systemName: systemImage)
                    .font(.glyph(.body, weight: .medium))
                    .foregroundStyle(.inkTertiary)
            }
            TextField(placeholder, text: $text)
                .font(.plex(.body))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
                .onSubmit(submit)
        }
        .padding(.horizontal, Spacing.m)
        .frame(height: 46)
        .background(Color.surface.opacity(0.7), in: RoundedRectangle(cornerRadius: Radius.xl, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Radius.xl, style: .continuous).strokeBorder(.fieldBorder))
    }
}

/// A round glass button beside a field: Browse, start a conversation, refresh rooms.
struct FieldButton: View {
    var label: String
    var systemImage: String
    var prominent = false
    var spinning = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: systemImage)
                .font(.glyph(.headline, weight: .semibold))
                .rotationEffect(.degrees(spinning ? 360 : 0))
                .animation(spinning ? .linear(duration: 0.9).repeatForever(autoreverses: false) : .default, value: spinning)
                .frame(width: 32, height: 32)
        }
        .modifier(GlassButtonStyle(prominent: prominent))
        .buttonBorderShape(.circle)
        .controlSize(.large)
        .accessibilityLabel(label)
    }
}

private struct GlassButtonStyle: ViewModifier {
    var prominent: Bool
    func body(content: Content) -> some View {
        if prominent {
            content.buttonStyle(.glassProminent).foregroundStyle(.onBrand)
        } else {
            content.buttonStyle(.glass).foregroundStyle(.ink)
        }
    }
}

/// A section title with an optional count beside it ("Sending now 3").
struct CountedHeader: View {
    var title: String
    var count: Int?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.xs) {
            Text(title).plexStyle(.section).foregroundStyle(.ink)
            if let count, count > 0 {
                Text(count.formatted()).font(.plex(.footnote)).monospacedDigit().foregroundStyle(.inkSecondary)
            }
            Spacer(minLength: 0)
        }
        .textCase(nil)
        .padding(.top, Spacing.xl)
        .padding(.bottom, Spacing.xxs)
        .accessibilityAddTraits(.isHeader)
    }
}
