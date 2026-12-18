import SwiftUI
@preconcurrency import RustyMailKern

/// Eine Gesprächszeile. Ungelesenes fett und mit Punkt.
struct Zeile: View {
    let zeile: ThreadZeile
    /// In „Entwürfe“ stehen die Empfänger, nicht die Absender.
    let entwurf: Bool

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Circle()
                .fill(zeile.ungelesen ? Color.accentColor : .clear)
                .frame(width: 8, height: 8)
                .padding(.top, 6)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(wer)
                        .font(.subheadline.weight(zeile.ungelesen ? .bold : .regular))
                        .lineLimit(1)
                    if zeile.anzahl > 1 {
                        Text("\(zeile.anzahl)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 4)
                    if zeile.hatAnhang {
                        Image(systemName: "paperclip").font(.caption).foregroundStyle(.secondary)
                            .accessibilityLabel("mit Anhang")
                    }
                    if zeile.markiert {
                        Image(systemName: "star.fill").font(.caption).foregroundStyle(.yellow)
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
                        .foregroundStyle(.orange)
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
        // Die ganze Zeile nimmt den Tipp an, nicht nur ihr Text: Der Knopf
        // darum hat den Stil `.plain`, und der reagiert sonst nur dort, wo
        // etwas gezeichnet ist — neben einem kurzen Betreff verpuffte der
        // Tipp (#1875).
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private var wer: String {
        let namen = zeile.beteiligte.joined(separator: ", ")
        if entwurf { return namen.isEmpty ? "Entwurf" : "An: \(namen)" }
        return namen.isEmpty ? "(unbekannt)" : namen
    }
}
