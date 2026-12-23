import SwiftUI
@preconcurrency import RustyMailKern

/// Eine offene Nachricht: der Kopf mit Abstand, darunter die Mail randlos — wie
/// auf dem Desktop. HTML erscheint sofort im Original; „Schlichte Ansicht“
/// zeigt stattdessen das flache Dokument des Kerns. Beide zeigen die gefaltete
/// Fassung, und die ``Faltleiste`` sagt, was fehlt.
struct Nachrichtenkarte: View {
    let nachricht: NachrichtAnsicht
    let bezug: String?
    /// Was davon zu sehen ist, ohne Verlauf und wiederholte Signatur.
    let koerper: Koerper
    let stapel: Stapel
    let umklappen: (@escaping (inout Stapel) -> Void) -> Void
    /// `nil`: Eine einzelne Nachricht zuzuklappen liesse nichts zu lesen übrig.
    let zuklappen: (() -> Void)?
    let bilder: Mailbilder
    let sperre: Sperre
    let schreiben: (Schreibart) -> Void
    let verweis: (URL) -> Void
    /// The timeline line comes from above / goes on below.
    let above: Bool
    let below: Bool
    /// The mail font from the settings, for mails that name none.
    let font: GenericFamily
    /// For attachments, fetched only when opened or shared.
    let quelle: any KernQuelle
    @State private var schlicht = false
    @Environment(\.farben) private var farben

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: 12) {
                TimelineCircle(message: nachricht)
                HStack(alignment: .top, spacing: 8) {
                    if let zuklappen {
                        Button(action: zuklappen) {
                            Nachrichtenkopf(nachricht: nachricht, bezug: bezug)
                        }
                        .buttonStyle(.plain)
                        .accessibilityHint("Klappt die Nachricht zu")
                        .accessibilityIdentifier("zuklappen")
                    } else {
                        Nachrichtenkopf(nachricht: nachricht, bezug: bezug)
                    }
                    menue
                }
            }
            .padding(.trailing, 16)
            .padding(.vertical, TimelineMetrics.top)
            let attachments = nachricht.anhaenge.filter { !$0.inline }
            if !attachments.isEmpty {
                // Outside the header: it is a button that folds the message.
                AttachmentList(attachments: attachments, quelle: quelle)
                    .padding(.leading, TimelineMetrics.content)
                    .padding(.trailing, 4)
                    .padding(.bottom, 8)
            }
            Faltleiste(nachricht: nachricht, stapel: stapel, umklappen: umklappen)
            if let html {
                switch sperre {
                case .laedt:
                    ProgressView().frame(maxWidth: .infinity).padding()
                case let .da(regeln) where !schlicht:
                    Originalblatt(
                        html: html, nachrichtId: nachricht.id, bilder: bilder, regeln: regeln, font: font,
                        versagt: { schlicht = true }, verweis: verweis
                    )
                case .da, .fehlt:
                    text
                }
            } else {
                text
            }
        }
        .timelineRail(above: above, below: below)
        .background(nachricht.vonMir ? farben.ownMessage : .clear)
    }

    private var html: String? {
        guard case let .html(_, _, html) = koerper, !html.allSatisfy(\.isWhitespace) else { return nil }
        return html
    }

    private var text: some View {
        Koerperansicht(koerper: koerper)
            .fontDesign(font == .serif ? .serif : .default)
            .schemaschrift(farben)
            .tint(farben.verweis)
            // Right of the line, like the header.
            .padding(.leading, TimelineMetrics.content)
            .padding(.trailing, 16)
            .padding(.top, 8)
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
    let bezug: String?
    @Environment(\.farben) private var farben

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Absendername(nachricht: nachricht, schrift: .headline)
            if let bezug { Bezugszeile(text: bezug) }
            let an = nachricht.an + nachricht.kopie
            if !an.isEmpty {
                Text("an " + an.map(name).joined(separator: ", "))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            // The date stands in the day row above.
            Text(timeOfDay(nachricht.gesendetAm))
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .schemaschrift(farben)
        .contentShape(Rectangle())
    }
}

/// Eine bekannte Nachricht als Zeile: Absender, Zeit, Anfang des Textes. Antippen klappt auf.
struct Zugeklappt: View {
    let nachricht: NachrichtAnsicht
    let bezug: String?
    let above: Bool
    let below: Bool
    let aufklappen: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        Button(action: aufklappen) {
            HStack(alignment: .top, spacing: 12) {
                TimelineCircle(message: nachricht)
                closedText
            }
            .padding(.trailing, 16)
            .padding(.vertical, TimelineMetrics.top)
            .frame(maxWidth: .infinity, alignment: .leading)
            .schemaschrift(farben)
            .contentShape(Rectangle())
            .timelineRail(above: above, below: below)
            .background(nachricht.vonMir ? farben.ownMessage : .clear)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Klappt die Nachricht auf")
        .accessibilityIdentifier("zugeklappt")
    }

    private var closedText: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                if nachricht.ungelesen {
                    Circle().fill(farben.ungelesen).frame(width: 8, height: 8)
                        .accessibilityLabel("ungelesen")
                }
                Absendername(nachricht: nachricht, schrift: .subheadline.weight(nachricht.ungelesen ? .bold : .regular))
                Spacer(minLength: 0)
                Text(timeOfDay(nachricht.gesendetAm))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let bezug { Bezugszeile(text: bezug) }
            Text(vorschau(nachricht.koerper))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
    }
}

/// „3 ältere Nachrichten“: ältere gelesene. Antippen löst das Bündel für dieses Gespräch auf.
struct Buendelzeile: View {
    let anzahl: Int
    let above: Bool
    let below: Bool
    let oeffnen: () -> Void

    var body: some View {
        Button(action: oeffnen) {
            Label("\(anzahl) ältere Nachrichten", systemImage: "chevron.up.chevron.down")
                .font(.footnote.weight(.medium))
                .foregroundStyle(.secondary)
                .padding(.leading, TimelineMetrics.content)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
                .timelineRail(above: above, below: below, anchor: nil)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("buendel")
    }
}

/// Der Name, bei eigenen Nachrichten mit „Du“ dahinter. Ein langer Name weicht der Marke.
private struct Absendername: View {
    let nachricht: NachrichtAnsicht
    let schrift: Font

    var body: some View {
        HStack(spacing: 8) {
            Text(name(nachricht.von))
                .font(schrift)
                .lineLimit(1)
            if nachricht.vonMir { DuMarke() }
        }
    }
}

/// In der Farbe, die in dieser App „eigen oder gewählt“ heisst.
private struct DuMarke: View {
    @Environment(\.farben) private var farben
    private var farbe: Color { farben.ungelesen }

    var body: some View {
        Text("Du")
            .font(.caption2.weight(.medium))
            .foregroundStyle(farbe)
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .background(farbe.opacity(0.12), in: RoundedRectangle(cornerRadius: 4))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(farbe.opacity(0.4)))
            .fixedSize()
    }
}

/// „↳ auf Jana Albrecht“: wo ein Seitenstrang ansetzt.
private struct Bezugszeile: View {
    let text: String

    var body: some View {
        Text("↳ \(text)")
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
    }
}

/// Der Name, sonst die Adresse.
func name(_ adresse: Adresse) -> String {
    guard let name = adresse.name, !name.allSatisfy(\.isWhitespace) else { return adresse.adresse }
    return name
}
