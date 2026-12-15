import Foundation
@preconcurrency import RustyMailKern

// Was der Desktop (apps/desktop: zitat_einleiten, vorbelegung,
// ohne_eigenen_text) und Android (Vorbelegung.kt) tun, für iOS: Das Datum
// formatiert jede Oberfläche selbst, der Kern liefert die Teile (`Zitat`).

/// „Name <adresse>", ein Komma im Namen in Anführungszeichen.
func adresseLesbar(_ adresse: Adresse) -> String {
    guard let name = adresse.name, !name.trimmingCharacters(in: .whitespaces).isEmpty, name != adresse.adresse else {
        return adresse.adresse
    }
    return name.contains(",") ? "\"\(name)\" <\(adresse.adresse)>" : "\(name) <\(adresse.adresse)>"
}

func adressfeld(_ adressen: [Adresse]) -> String {
    adressen.map(adresseLesbar).joined(separator: ", ")
}

/// Die Zeile über dem Zitat, bei Weiterleitungen der Kopf der weitergeleiteten Nachricht.
func zitatEinleiten(_ art: Schreibart, _ zitat: Zitat, zone: TimeZone = .current) -> String {
    let kopf = zitatKopf(art, zitat, zone: zone)
    return art == .weiterleiten ? "\(kopf)\n\n\(zitat.text)" : "\(kopf)\n\(zitat.text)"
}

/// Nur die Einleitung, ohne das Original — für `zitat_dokument`, das das
/// Original formatiert dahinter setzt.
func zitatKopf(_ art: Schreibart, _ zitat: Zitat, zone: TimeZone = .current) -> String {
    let datum = zitatZeit(zitat.gesendetAm, zone: zone)
    guard art == .weiterleiten else {
        return "Am \(datum) schrieb \(adresseLesbar(zitat.von)):"
    }
    var kopf = "---------- Weitergeleitete Nachricht ----------\n"
    kopf += "Von: \(adresseLesbar(zitat.von))\n"
    kopf += "Datum: \(datum)\n"
    kopf += "Betreff: \(zitat.betreff)\n"
    kopf += "An: \(adressfeld(zitat.an))"
    if !zitat.kopie.isEmpty { kopf += "\nKopie: \(adressfeld(zitat.kopie))" }
    return kopf
}

/// Womit das Textfeld beginnt: oben Platz zum Schreiben, darunter die
/// Signatur, bei Antworten zuletzt das Zitat.
func vorbelegung(signatur: String?, zitat: String?) -> String {
    [signatur, zitat].compactMap { $0 }.map { "\n\n\($0)" }.joined()
}

/// Nichts geschrieben. In einer neuen Mail zählt die Signatur allein nicht.
func ohneEigenenText(_ art: Schreibart, _ text: String) -> Bool {
    let rein = text.trimmingCharacters(in: .whitespacesAndNewlines)
    return rein.isEmpty || (art == .neu && rein.hasPrefix("-- \n"))
}

/// Nichts eingetragen: kein Kopffeld und kein eigener Text. Ein Betreff allein ist Inhalt.
func ohneInhalt(_ inhalt: Entwurfsinhalt) -> Bool {
    [inhalt.an, inhalt.kopie, inhalt.blindkopie, inhalt.betreff]
        .allSatisfy { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        && ohneEigenenText(inhalt.art, inhalt.text)
}
