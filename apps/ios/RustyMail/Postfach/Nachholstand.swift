import SwiftUI

/// Was noch kommt, oder dass nichts mehr kommt: unter der letzten Zeile und,
/// bei Filter oder anderer Sortierung, über der Liste.
struct Nachholstand: View {
    let ende: Listenende
    let holen: () -> Void
    @Environment(\.farben) private var farben
    @Environment(\.multilineTextAlignment) private var ausrichtung

    var body: some View {
        switch ende {
        case .blaettert:
            ProgressView()
        case .laedt:
            HStack(spacing: 10) {
                ProgressView()
                leise(T.fetchingOlder)
            }
            .frame(minHeight: 44)
            .accessibilityElement(children: .combine)
        case .knopf:
            knopf(T.fetchOlder)
        case .offline:
            leise(T.offlineOlderOnServer)
            knopf(T.retry)
        case let .fehler(grund):
            Text(T.notFetched(grund))
                .font(.footnote)
                .foregroundStyle(farben.fehler)
                .fixedSize(horizontal: false, vertical: true)
            knopf(T.retry)
        case .alles:
            leise(T.noOlderMails)
        }
    }

    private func leise(_ text: String) -> some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(farben.gedaempft)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func knopf(_ name: String) -> some View {
        Button(action: holen) {
            Text(name)
                .font(.subheadline.weight(.medium))
                // Ein Knopf setzt seinen Text sonst mittig, auch über der Liste.
                .multilineTextAlignment(ausrichtung)
                .frame(minHeight: 44)
                .contentShape(.rect)
        }
        // Sonst nähme in einer Liste die ganze Zeile den Tipp.
        .buttonStyle(.borderless)
        .accessibilityIdentifier("nachholen")
    }
}
