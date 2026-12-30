import SwiftUI

/// The name of a sender. A tap shows the whole address in a bubble over the
/// page; the header stays as it is (#2057).
struct SenderAddress<Name: View>: View {
    let address: String
    @ViewBuilder let name: Name
    @State private var shown = false

    var body: some View {
        Button { shown = true } label: {
            name.contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityHint(T.showAddress)
        .accessibilityIdentifier("senderName")
        .popover(isPresented: $shown) {
            Text(address)
                // A long address breaks, it is never cut off.
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .accessibilityIdentifier("senderAddress")
                // A bubble on the iPhone too, not a sheet.
                .presentationCompactAdaptation(.popover)
        }
    }
}
