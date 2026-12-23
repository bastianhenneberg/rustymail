import SwiftUI
@preconcurrency import RustyMailKern

/// Above a mail with remote images. They tell the sender that and when the
/// mail was open: ask first — unless the sender is approved and the mail
/// server confirmed it is really them. As on Android (`Bilderleiste.kt`).
struct ImageBar: View {
    let messageId: String
    let bilder: Mailbilder
    @State private var failure: String?
    @Environment(\.farben) private var farben

    private var state: RemoteContentState? { bilder.states[messageId] }
    private var sender: String { state?.sender ?? "" }

    var body: some View {
        if !bilder.allowed(messageId) {
            bar(blockedText) {
                Button("Bilder laden") { bilder.erlauben(messageId) }
                    .accessibilityIdentifier("bilderLaden")
                if state?.permission == .notAllowed, !sender.isEmpty {
                    Button("Immer von \(sender) laden") { act { try await bilder.approve(sender) } }
                        .accessibilityIdentifier("bilderImmer")
                }
            }
        } else if state?.permission == .allowed, !bilder.erlaubt.contains(messageId) {
            bar("Bilder von \(sender) laden automatisch.") {
                Button("Nicht mehr automatisch laden") { act { try await bilder.revoke(sender) } }
                    .accessibilityIdentifier("bilderNichtMehr")
            }
        }
    }

    private var blockedText: String {
        if let failure { return failure }
        if state?.permission == .unverified {
            return "Absender nicht bestätigt, Bilder bleiben aus. Die Mail nennt \(sender), aber dein Mailserver konnte das nicht bestätigen."
        }
        return "Bilder gesperrt: Sie verraten dem Absender, wann du liest."
    }

    private func act(_ work: @escaping @MainActor () async throws -> Void) {
        Task {
            do {
                try await work()
                failure = nil
            } catch {
                failure = alsMeldung(error)
            }
        }
    }

    private func bar<Buttons: View>(_ text: String, @ViewBuilder buttons: () -> Buttons) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(text)
                .font(.footnote)
                .foregroundStyle(farben.text)
                .fixedSize(horizontal: false, vertical: true)
            // Side by side when they fit, otherwise one below the other.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 16) { buttons() }
                VStack(alignment: .leading, spacing: 6) { buttons() }
            }
            .font(.footnote.weight(.medium))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(farben.flaeche)
    }
}
