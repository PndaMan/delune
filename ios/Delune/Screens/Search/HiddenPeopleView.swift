import SwiftUI

/// Everyone whose results Search hides on this phone, each with a way back.
struct HiddenPeopleView: View {
    @Environment(SearchModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(model.hidden.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }, id: \.self) { name in
                    FlatRow(name) {
                        PeerAvatar(username: name, size: 40, tint: SharerMark.colour(for: name), picture: true)
                    } trailing: {
                        Button("Unhide") {
                            withAnimation(.smooth) { model.setHidden(name, false) }
                            Haptics.light()
                        }
                        .buttonStyle(.glass)
                        .font(.plex(size: 14, weight: .medium, relativeTo: .subheadline))
                        .foregroundStyle(.ink)
                    }
                    .flatListRow()
                }
            }
            .flatList()
            .overlay {
                if model.hidden.isEmpty {
                    Text("Nobody hidden")
                        .font(.plex(.body))
                        .foregroundStyle(.inkSecondary)
                }
            }
            .navigationTitle("Hidden people")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}
