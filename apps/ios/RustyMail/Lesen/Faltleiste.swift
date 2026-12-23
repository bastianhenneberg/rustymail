import SwiftUI
@preconcurrency import RustyMailKern

/// Über einer offenen Nachricht, gebaut wie die Leiste gesperrter Bilder: was
/// ausgeblendet ist und je ein Knopf, es zu zeigen. Über der Mail, nicht in
/// ihr: Bei langem Verlauf bleibt „Verlauf ausblenden“ in Reichweite.
struct Faltleiste: View {
    let nachricht: MessageInfo
    let stapel: Stapel
    let umklappen: (@escaping (inout Stapel) -> Void) -> Void

    var body: some View {
        if let faltung = nachricht.quoteFold {
            let verlaufOffen = stapel.verlaufOffen.contains(nachricht.id)
            let signaturOffen = stapel.signaturOffen.contains(nachricht.id)
            // Bei offenem Verlauf steht die Mail ganz da, samt Signatur.
            if let zeile = faltung.signatureLine, faltung.withoutSignature != nil, !verlaufOffen {
                Hinweiszeile(
                    text: "Signatur wie zuvor: \(zeile)",
                    knopf: signaturOffen ? "Signatur kürzen" : "Ganze Signatur",
                    kennung: "signaturUmklappen"
                ) { umklappen { $0.signaturOffen.umschalten(nachricht.id) } }
            }
            if faltung.withoutQuote != nil {
                Hinweiszeile(
                    text: verlaufstext(Int(faltung.quotedCount), offen: verlaufOffen),
                    knopf: verlaufOffen ? "Verlauf ausblenden" : "Verlauf zeigen",
                    kennung: "verlaufUmklappen"
                ) { umklappen { $0.verlaufOffen.umschalten(nachricht.id) } }
            }
        }
    }
}

func verlaufstext(_ zitierte: Int, offen: Bool) -> String {
    if offen { return "Verlauf eingeblendet" }
    return zitierte == 1
        ? "1 zitierte Nachricht ausgeblendet, sie steht im Gespräch"
        : "\(zitierte) zitierte Nachrichten ausgeblendet, alle stehen im Gespräch"
}
