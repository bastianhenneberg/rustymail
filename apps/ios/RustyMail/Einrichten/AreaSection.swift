import SwiftUI
@preconcurrency import RustyMailKern

/// What an account is for: private or business (#12062). The same when setting
/// up an account and in its settings.
struct AreaSection: View {
    @Binding var area: AccountArea

    var body: some View {
        Section {
            Picker(T.area, selection: $area) {
                Text(T.areaPrivate).tag(AccountArea.private)
                Text(T.areaBusiness).tag(AccountArea.business)
            }
            .accessibilityIdentifier("area")
        } footer: {
            Text(T.areaExplained)
        }
    }
}
