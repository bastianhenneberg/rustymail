import SwiftUI
@preconcurrency import RustyMailKern

/// Eine Gesprächszeile: Kreis, Namen, Betreff. Ungelesenes fett und mit Punkt.
struct Zeile: View {
    let zeile: ThreadZeile
    /// Ein Entwurf ohne Empfänger heisst „Entwurf“, nicht „(unbekannt)“.
    let entwurf: Bool
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Circle()
                .fill(zeile.ungelesen ? farben.ungelesen : .clear)
                .frame(width: 8, height: 8)
                // Mittig neben dem Kreis.
                .frame(height: Absenderkreis.breite)
                .accessibilityHidden(true)
            Absenderkreis(bild: zeile.absenderbild)
                .padding(.leading, 6)
                .padding(.trailing, 12)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(beteiligteLesbar(zeile, entwurf: entwurf))
                        .font(.subheadline.weight(zeile.ungelesen ? .bold : .regular))
                        .lineLimit(1)
                    if zeile.anzahl > 1 { MessageCount(count: zeile.anzahl) }
                    Spacer(minLength: 4)
                    if zeile.hatAnhang {
                        Image(systemName: "paperclip").font(.caption).foregroundStyle(.secondary)
                            .accessibilityLabel("mit Anhang")
                    }
                    if zeile.markiert {
                        Image(systemName: "star.fill").font(.caption).foregroundStyle(farben.stern)
                            .accessibilityLabel("markiert")
                    }
                    Text(kurzeZeit(zeile.letzteNachrichtAm))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Text(zeile.betreff.isEmpty ? "(ohne Betreff)" : zeile.betreff)
                    .font(.subheadline.weight(zeile.ungelesen ? .semibold : .regular))
                    .lineLimit(1)
                if let bis = zeile.schlummertBis {
                    Label("Schlummert bis \(wannLesbar(bis: Date(millisekunden: bis), jetzt: .now))", systemImage: "alarm")
                        .font(.caption)
                        .foregroundStyle(farben.warnung)
                }
                if !zeile.vorschau.isEmpty {
                    Text(zeile.vorschau)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
            }
        }
        .padding(.vertical, 4)
        .schemaschrift(farben)
        // Die ganze Zeile nimmt den Tipp an, nicht nur ihr Text: Der Knopf
        // darum hat den Stil `.plain`, und der reagiert sonst nur dort, wo
        // etwas gezeichnet ist — neben einem kurzen Betreff verpuffte der
        // Tipp (#1875).
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Wer in der Zeile steht, fertig vom Kern: Namen, in „Gesendet“ und
/// „Entwürfe“ schon mit „An: “ davor. Hier kommt nur dazu, was gilt, wenn er
/// niemanden nennt.
func beteiligteLesbar(_ zeile: ThreadZeile, entwurf: Bool) -> String {
    let namen = zeile.beteiligte.joined(separator: ", ")
    if !namen.isEmpty { return namen }
    return entwurf ? "Entwurf" : "(unbekannt)"
}

/// How many messages a conversation holds, own replies from “Gesendet”
/// included (the core counts them, `gespraech_anzahl`). A small box like on
/// the desktop, so it reads as a count and not as part of the name. One
/// message shows no number.
struct MessageCount: View {
    let count: UInt32
    @Environment(\.farben) private var farben

    var body: some View {
        Text("\(count)")
            .font(.caption.weight(.semibold))
            .monospacedDigit()
            .foregroundStyle(farben.text)
            .padding(.horizontal, 5)
            .frame(minWidth: 20)
            .background(farben.flaeche, in: RoundedRectangle(cornerRadius: 5))
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(farben.linie ?? Color(uiColor: .separator)))
            .fixedSize()
            .accessibilityLabel("\(count) Nachrichten")
            .accessibilityIdentifier("anzahl")
    }
}
