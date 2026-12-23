import Foundation
@preconcurrency import RustyMailKern

// Was der Desktop (apps/desktop: zitat_einleiten, vorbelegung,
// ohne_eigenen_text) und Android (Vorbelegung.kt) tun, für iOS: Das Datum
// formatiert jede Oberfläche selbst, der Kern liefert die Teile (`Zitat`).

/// „Name <adresse>", ein Komma im Namen in Anführungszeichen.
func adresseLesbar(_ adresse: Address) -> String {
    guard let name = adresse.name, !name.trimmingCharacters(in: .whitespaces).isEmpty, name != adresse.address else {
        return adresse.address
    }
    return name.contains(",") ? "\"\(name)\" <\(adresse.address)>" : "\(name) <\(adresse.address)>"
}

func adressfeld(_ adressen: [Address]) -> String {
    adressen.map(adresseLesbar).joined(separator: ", ")
}

/// Die Zeile über dem Zitat, bei Weiterleitungen der Kopf der weitergeleiteten Nachricht.
func zitatEinleiten(_ art: ComposeKind, _ zitat: Quote, zone: TimeZone = .current) -> String {
    let kopf = zitatKopf(art, zitat, zone: zone)
    return art == .forward ? "\(kopf)\n\n\(zitat.text)" : "\(kopf)\n\(zitat.text)"
}

/// Nur die Einleitung, ohne das Original — für `zitat_dokument`, das das
/// Original formatiert dahinter setzt.
func zitatKopf(_ art: ComposeKind, _ zitat: Quote, zone: TimeZone = .current) -> String {
    let datum = zitatZeit(zitat.sentAt, zone: zone)
    guard art == .forward else {
        return T.quoteAttribution(datum, adresseLesbar(zitat.from))
    }
    // The header follows the app's language: it goes into the mail, and the
    // person sees and can change it before sending (#11774, plan 2.1).
    var zeilen = [
        T.forwardHeader,
        T.forwardFrom(adresseLesbar(zitat.from)),
        T.forwardDate(datum),
        T.forwardSubject(zitat.subject),
        T.forwardTo(adressfeld(zitat.to)),
    ]
    if !zitat.cc.isEmpty { zeilen.append(T.forwardCc(adressfeld(zitat.cc))) }
    return zeilen.joined(separator: "\n")
}

/// Womit das Textfeld beginnt: oben Platz zum Schreiben, darunter die
/// Signatur, bei Antworten zuletzt das Zitat.
func vorbelegung(signatur: String?, zitat: String?) -> String {
    [signatur, zitat].compactMap { $0 }.map { "\n\n\($0)" }.joined()
}

/// Nichts geschrieben. In einer neuen Mail zählt die Signatur allein nicht.
func ohneEigenenText(_ art: ComposeKind, _ text: String) -> Bool {
    let rein = text.trimmingCharacters(in: .whitespacesAndNewlines)
    return rein.isEmpty || (art == .new && rein.hasPrefix("-- \n"))
}

/// Nichts eingetragen: kein Kopffeld und kein eigener Text. Ein Betreff allein ist Inhalt.
func ohneInhalt(_ inhalt: DraftContent) -> Bool {
    [inhalt.to, inhalt.cc, inhalt.bcc, inhalt.subject]
        .allSatisfy { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        && ohneEigenenText(inhalt.kind, inhalt.text)
}
