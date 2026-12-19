import SwiftUI
@preconcurrency import RustyMailKern

/// Eine offene Nachricht: der Kopf mit Abstand, darunter die Mail randlos — wie
/// auf dem Desktop. HTML erscheint sofort im Original; „Schlichte Ansicht“
/// zeigt stattdessen das flache Dokument des Kerns.
struct Nachrichtenkarte: View {
    let nachricht: NachrichtAnsicht
    let bilder: Mailbilder
    let sperre: Sperre
    let schreiben: (Schreibart) -> Void
    let verweis: (URL) -> Void
    @State private var schlicht = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: 8) {
                Nachrichtenkopf(nachricht: nachricht)
                menue
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            if let html {
                switch sperre {
                case .laedt:
                    ProgressView().frame(maxWidth: .infinity).padding()
                case let .da(regeln) where !schlicht:
                    Originalblatt(
                        html: html, nachrichtId: nachricht.id, bilder: bilder, regeln: regeln,
                        versagt: { schlicht = true }, verweis: verweis
                    )
                case .da, .fehlt:
                    text
                }
            } else {
                text
            }
        }
    }

    private var html: String? {
        guard case let .html(_, _, html) = nachricht.koerper, !html.allSatisfy(\.isWhitespace) else { return nil }
        return html
    }

    private var text: some View {
        Koerperansicht(koerper: nachricht.koerper)
            .padding(.horizontal, 16)
            .padding(.bottom, 16)
    }

    private var menue: some View {
        Menu {
            Button("Antworten", systemImage: "arrowshape.turn.up.left") { schreiben(.antworten) }
            Button("Allen antworten", systemImage: "arrowshape.turn.up.left.2") { schreiben(.allenAntworten) }
            Button("Weiterleiten", systemImage: "arrowshape.turn.up.right") { schreiben(.weiterleiten) }
            if html != nil, case .da = sperre {
                Divider()
                Button(schlicht ? "Originalansicht" : "Schlichte Ansicht", systemImage: schlicht ? "doc.richtext" : "doc.plaintext") {
                    schlicht.toggle()
                }
            }
        } label: {
            Label("Mehr zu dieser Nachricht", systemImage: "ellipsis")
                .labelStyle(.iconOnly)
                // Gross genug für den Daumen.
                .frame(width: 44, height: 32)
                .contentShape(Rectangle())
        }
        .accessibilityIdentifier("nachrichtMehr")
    }
}

/// Absender, Empfänger, Datum, Anhänge.
private struct Nachrichtenkopf: View {
    let nachricht: NachrichtAnsicht

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name(nachricht.von))
                .font(.headline)
                .lineLimit(1)
            let an = nachricht.an + nachricht.kopie
            if !an.isEmpty {
                Text("an " + an.map(name).joined(separator: ", "))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            Text(langeZeit(nachricht.gesendetAm))
                .font(.caption)
                .foregroundStyle(.secondary)
            ForEach(nachricht.anhaenge.filter { !$0.inline }, id: \.id) { anhang in
                Label(
                    "\(anhang.dateiname) · \(ByteCountFormatter.string(fromByteCount: Int64(anhang.groesse), countStyle: .file))",
                    systemImage: "paperclip"
                )
                .font(.footnote)
                .padding(.top, 4)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Der Name, sonst die Adresse.
func name(_ adresse: Adresse) -> String {
    guard let name = adresse.name, !name.allSatisfy(\.isWhitespace) else { return adresse.adresse }
    return name
}
