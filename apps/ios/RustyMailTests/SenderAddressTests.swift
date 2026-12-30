import SwiftUI
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// The tap itself is clicked in `SenderAddressTour`.
@MainActor
@Suite("Sender address")
struct SenderAddressTests {
    /// The header is as high as its two lines of text alone, however long the
    /// address is, and with or without the button that folds (#2057).
    @Test func theHeaderIsNoHigherThanItsText() {
        let plain = height(VStack(alignment: .leading, spacing: 2) {
            Text("Anna").font(.headline).lineLimit(1)
            Text(T.toNames("Max")).font(.caption).lineLimit(2)
        })
        #expect(plain > 0)
        for address in ["anna@example.org", String(repeating: "long.", count: 30) + "anna@example.org"] {
            var message = nachricht("1")
            message.from = Address(name: "Anna", address: address)
            message.to = [Address(name: "Max", address: "max@example.org")]
            for fold in [nil, {}] as [(() -> Void)?] {
                #expect(height(Nachrichtenkopf(nachricht: message, bezug: nil, timeAbove: true, fold: fold)) == plain)
            }
        }
    }

    private func height(_ view: some View) -> CGFloat {
        UIHostingController(rootView: view).sizeThatFits(in: CGSize(width: 280, height: 1000)).height
    }
}
