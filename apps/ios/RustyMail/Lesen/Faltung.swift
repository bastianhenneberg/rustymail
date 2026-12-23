@preconcurrency import RustyMailKern

/// Die gekürzten Fassungen einer Nachricht. Was wegfallen darf, entscheidet
/// der Kern (`faden.rs`): nur, was nachweislich schon im Gespräch steht.
struct Fassungen: Sendable {
    let ohneVerlauf: Body?
    let ohneSignatur: Body?
}

/// Macht aus den Faltungen des Kerns Körper, je Nachricht. Das HTML zerlegt der
/// Kern — das rechnet, deshalb nie auf dem Hauptthread.
@concurrent
func fassungen(
    _ nachrichten: [MessageInfo],
    zerlegen: @Sendable (String) -> MailDocument = { documentFromHtml(html: $0) }
) async -> [String: Fassungen] {
    var alle: [String: Fassungen] = [:]
    for nachricht in nachrichten {
        guard let faltung = nachricht.quoteFold, faltung.withoutQuote != nil || faltung.withoutSignature != nil else { continue }
        func gekuerzt(_ inhalt: String) -> Body {
            switch nachricht.body {
            case .text: .text(content: inhalt)
            case let .html(_, textErsatz, _): .html(document: zerlegen(inhalt), textFallback: textErsatz, html: inhalt)
            }
        }
        alle[nachricht.id] = Fassungen(
            ohneVerlauf: faltung.withoutQuote.map(gekuerzt),
            ohneSignatur: faltung.withoutSignature.map(gekuerzt)
        )
    }
    return alle
}

/// Was von einer Nachricht zu sehen ist: ohne belegten Verlauf, ohne
/// wiederholte Signatur — je nachdem, was aufgeklappt ist.
func sichtbar(_ nachricht: MessageInfo, _ fassungen: Fassungen?, _ stapel: Stapel) -> Body {
    guard let fassungen, !stapel.verlaufOffen.contains(nachricht.id) else { return nachricht.body }
    let ohneSignatur = stapel.signaturOffen.contains(nachricht.id) ? nil : fassungen.ohneSignatur
    return ohneSignatur ?? fassungen.ohneVerlauf ?? nachricht.body
}
