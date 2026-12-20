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
                leise("Ältere Mails werden geholt …")
            }
            .frame(minHeight: 44)
            .accessibilityElement(children: .combine)
        case .knopf:
            knopf("Ältere vom Server holen")
        case .offline:
            leise("Offline. Ältere Mails liegen auf dem Server.")
            knopf("Erneut versuchen")
        case let .fehler(grund):
            Text("Nicht geholt: \(grund)")
                .font(.footnote)
                .foregroundStyle(farben.fehler)
                .fixedSize(horizontal: false, vertical: true)
            knopf("Erneut versuchen")
        case .alles:
            leise("Keine älteren Mails in diesem Ordner.")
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
