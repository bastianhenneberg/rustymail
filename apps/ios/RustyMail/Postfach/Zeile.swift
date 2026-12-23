import SwiftUI
@preconcurrency import RustyMailKern

/// Eine Gesprächszeile: Kreis, Namen, Betreff. Ungelesenes fett und mit Punkt.
struct Zeile: View {
    let zeile: ThreadSummary
    /// Ein Entwurf ohne Empfänger heisst „Entwurf“, nicht „(unbekannt)“.
    let entwurf: Bool
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Circle()
                .fill(zeile.unread ? farben.ungelesen : .clear)
                .frame(width: 8, height: 8)
                // Mittig neben dem Kreis.
                .frame(height: Absenderkreis.breite)
                .accessibilityHidden(true)
            Absenderkreis(bild: zeile.senderAvatar)
                .padding(.leading, 6)
                .padding(.trailing, 12)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    // In front of the names, as on the desktop and on Android:
                    // always at the same spot, however long the names are.
                    if zeile.answered {
                        Image(systemName: "arrowshape.turn.up.left").font(.caption).foregroundStyle(.secondary)
                            .accessibilityLabel(T.answered)
                    }
                    Text(beteiligteLesbar(zeile, entwurf: entwurf))
                        .font(.subheadline.weight(zeile.unread ? .bold : .regular))
                        .lineLimit(1)
                    if zeile.count > 1 { MessageCount(count: zeile.count) }
                    Spacer(minLength: 4)
                    if zeile.hasAttachment {
                        Image(systemName: "paperclip").font(.caption).foregroundStyle(.secondary)
                            .accessibilityLabel(T.withAttachmentA11y)
                    }
                    if zeile.flagged {
                        Image(systemName: "star.fill").font(.caption).foregroundStyle(farben.stern)
                            .accessibilityLabel(T.flaggedA11y)
                    }
                    Text(kurzeZeit(zeile.lastMessageAt))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Text(zeile.subject.isEmpty ? T.subjectMissing : zeile.subject)
                    .font(.subheadline.weight(zeile.unread ? .semibold : .regular))
                    .lineLimit(1)
                if let bis = zeile.snoozedUntil {
                    Label(T.snoozedUntilLabel(wannLesbar(bis: Date(millisekunden: bis), jetzt: .now)), systemImage: "alarm")
                        .font(.caption)
                        .foregroundStyle(farben.warnung)
                }
                if !zeile.preview.isEmpty {
                    Text(zeile.preview)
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
func beteiligteLesbar(_ zeile: ThreadSummary, entwurf: Bool) -> String {
    let namen = zeile.participants.joined(separator: ", ")
    if !namen.isEmpty { return namen }
    return entwurf ? T.draft : T.unknownSender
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
            .accessibilityLabel(T.messageCount(Int(count)))
            .accessibilityIdentifier("anzahl")
    }
}
