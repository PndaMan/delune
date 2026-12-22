import SwiftUI

/// Everyone whose results Search hides on this phone, each with a way back.
struct HiddenPeopleView: View {
    @Environment(SearchModel.self) private var model

    var body: some View {
        NavigationStack {
            List {
                SheetTitle("Hidden people").titleRow()
                if model.hidden.isEmpty {
                    EmptyState("Nobody hidden", illumination: 1).titleRow()
                }
                ForEach(model.hidden.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }, id: \.self) { name in
                    FlatRow(name) {
                        PeerAvatar(username: name, size: AvatarSize.row, tint: .inkSecondary, picture: true)
                    } trailing: {
                        Button("Unhide") {
                            withAnimation(.smooth) { model.setHidden(name, false) }
                            Haptics.impact()
                        }
                        .rowButton()
                    }
                    .flatListRow()
                }
            }
            .flatList()
            // Unhiding is live, so the sheet only closes.
            .sheetBar("Hidden people")
        }
    }
}
