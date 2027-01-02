import SwiftUI

/// "Alle · Privat · Geschäftlich" above the accounts: which of them the
/// mailbox shows (#12120). It stays while accounts and folders scroll.
struct AreaSwitch: View {
    let modell: PostfachModell
    @Environment(\.farben) private var farben

    var body: some View {
        Picker(T.area, selection: Binding(
            get: { modell.area },
            set: { filter in Task { await modell.chooseArea(filter) } }
        )) {
            ForEach(AreaFilter.allCases, id: \.self) { Text($0.name).tag($0) }
        }
        .pickerStyle(.segmented)
        .accessibilityIdentifier("areaSwitch")
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        // Opaque: the rows scroll through below.
        .background(farben.formgrund ?? Color(uiColor: .systemGroupedBackground))
    }
}
