import SwiftUI
@preconcurrency import RustyMailKern

/// Der Textkörper einer Nachricht, schlicht: das flache Dokument des Kerns,
/// mit SwiftUI gezeichnet. Kein Browser, kein Netz — Bilder stehen als
/// Platzhalter da. Für Textmails, und für HTML auf Wunsch statt des Originals.
///
/// Ein angetippter Verweis geht an die Umgebung (`openURL`); der Bildschirm
/// fragt, bevor er etwas öffnet.
struct Koerperansicht: View {
    let koerper: Koerper

    var body: some View {
        switch koerper {
        case let .text(inhalt):
            Text(inhalt)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        case let .html(dokument, _, _):
            VStack(alignment: .leading, spacing: 8) {
                ForEach(Array(dokument.bloecke.enumerated()), id: \.offset) { _, block in
                    Blockansicht(block: block)
                }
            }
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct Blockansicht: View {
    let block: Block

    var body: some View {
        switch block {
        case let .absatz(abschnitte, zitatebene):
            Zitiert(ebene: Int(zitatebene)) {
                Text(text(abschnitte))
            }
        case let .ueberschrift(stufe, abschnitte):
            Text(text(abschnitte))
                .font(stufe <= 2 ? Font.title2.bold() : Font.title3.bold())
        case let .listenpunkt(abschnitte, ebene, nummer):
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(nummer.map { "\($0)." } ?? "•")
                    .frame(width: 22, alignment: .trailing)
                Text(text(abschnitte))
            }
            .padding(.leading, CGFloat(ebene) * 16)
        case .trennlinie:
            Divider()
        case let .bild(_, alt):
            Text(alt.isEmpty ? "Bild" : "Bild: \(alt)")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(.quaternary, in: RoundedRectangle(cornerRadius: 6))
        case let .tabellenzeile(zellen, kopfzeile):
            HStack(alignment: .top, spacing: 12) {
                ForEach(Array(zellen.enumerated()), id: \.offset) { _, zelle in
                    Text(zelle)
                        .font(.callout.weight(kopfzeile ? .bold : .regular))
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    /// Fett, kursiv und Verweise. Ein Verweis wird nur angezeigt, wenn er eine
    /// Adresse ist; geöffnet wird er erst nach Rückfrage.
    private func text(_ abschnitte: [Abschnitt]) -> AttributedString {
        var ergebnis = AttributedString()
        for abschnitt in abschnitte {
            var stueck = AttributedString(abschnitt.text)
            var schrift = Font.body
            if abschnitt.fett { schrift = schrift.bold() }
            if abschnitt.kursiv { schrift = schrift.italic() }
            stueck.font = schrift
            if let verweis = abschnitt.verweis, let adresse = URL(string: verweis) {
                stueck.link = adresse
                stueck.underlineStyle = .single
            }
            ergebnis += stueck
        }
        return ergebnis
    }
}

/// Zitiertes mit einem Strich je Ebene am Rand, wie in Mailprogrammen üblich.
private struct Zitiert<Inhalt: View>: View {
    let ebene: Int
    @ViewBuilder let inhalt: () -> Inhalt

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            ForEach(0..<ebene, id: \.self) { _ in
                Rectangle()
                    .fill(.tertiary)
                    .frame(width: 3)
            }
            inhalt()
                .foregroundStyle(ebene > 0 ? HierarchicalShapeStyle.secondary : .primary)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
