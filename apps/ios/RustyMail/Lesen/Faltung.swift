@preconcurrency import RustyMailKern

/// Die gekürzten Fassungen einer Nachricht. Was wegfallen darf, entscheidet
/// der Kern (`faden.rs`): nur, was nachweislich schon im Gespräch steht.
struct Fassungen: Sendable {
    let ohneVerlauf: Koerper?
    let ohneSignatur: Koerper?
}

/// Macht aus den Faltungen des Kerns Körper, je Nachricht. Das HTML zerlegt der
/// Kern — das rechnet, deshalb nie auf dem Hauptthread.
@concurrent
func fassungen(
    _ nachrichten: [NachrichtAnsicht],
    zerlegen: @Sendable (String) -> Dokument = { dokumentAusHtml(html: $0) }
) async -> [String: Fassungen] {
    var alle: [String: Fassungen] = [:]
    for nachricht in nachrichten {
        guard let faltung = nachricht.faltung, faltung.ohneVerlauf != nil || faltung.ohneSignatur != nil else { continue }
        func gekuerzt(_ inhalt: String) -> Koerper {
            switch nachricht.koerper {
            case .text: .text(inhalt: inhalt)
            case let .html(_, textErsatz, _): .html(dokument: zerlegen(inhalt), textErsatz: textErsatz, html: inhalt)
            }
        }
        alle[nachricht.id] = Fassungen(
            ohneVerlauf: faltung.ohneVerlauf.map(gekuerzt),
            ohneSignatur: faltung.ohneSignatur.map(gekuerzt)
        )
    }
    return alle
}

/// Was von einer Nachricht zu sehen ist: ohne belegten Verlauf, ohne
/// wiederholte Signatur — je nachdem, was aufgeklappt ist.
func sichtbar(_ nachricht: NachrichtAnsicht, _ fassungen: Fassungen?, _ stapel: Stapel) -> Koerper {
    guard let fassungen, !stapel.verlaufOffen.contains(nachricht.id) else { return nachricht.koerper }
    let ohneSignatur = stapel.signaturOffen.contains(nachricht.id) ? nil : fassungen.ohneSignatur
    return ohneSignatur ?? fassungen.ohneVerlauf ?? nachricht.koerper
}
