import Foundation
@preconcurrency import RustyMailKern

/// Was im Formular steht. Ports als Text, so wie getippt. Bei JMAP ist
/// `imapHost` der Server und `imapPort` sein Port; SMTP gibt es dort nicht.
///
/// Die Regeln hier sind dieselben wie in der Android-App
/// (`EinrichtenViewModel.kt`, `Leseverschluesselung.kt`) und auf dem Desktop.
struct Kontoformular: Equatable, Sendable {
    var protokoll: Protokoll = .imap
    var adresse = ""
    var absendername = ""
    var passwort = ""
    var benutzer = ""
    var imapHost = ""
    var imapPort = "993"
    /// Beim Lesen STARTTLS statt TLS (nur IMAP).
    var starttls = false
    var smtpHost = ""
    var smtpPort = "465"
}

private let jmapPort = 443
private let imapsPort = 993
private let smtpsPort: UInt16 = 465
private let lesenTls = "993"
private let lesenStarttls = "143"

/// Was sich aus der Adresse ergibt, solange niemand es selbst eingetragen hat:
/// Server `imap.<domain>` und `smtp.<domain>`. Der Benutzername bleibt leer und
/// gilt dann als die Adresse. Bei JMAP gibt es keine Vorbelegung: Der
/// JMAP-Server hat keinen üblichen Namen.
func vorbelegen(vorher: Kontoformular, nachher: Kontoformular) -> Kontoformular {
    if vorher.adresse == nachher.adresse { return nachher }
    let alt = domain(vorher.adresse)
    let neu = domain(nachher.adresse)
    // Nur was von hier stammt, zieht mit: leer oder genau die alte Vorbelegung.
    func mitziehen(_ feld: String, _ vorsilbe: String) -> String {
        if feld.isEmpty || (!alt.isEmpty && feld == "\(vorsilbe).\(alt)") {
            return neu.isEmpty ? "" : "\(vorsilbe).\(neu)"
        }
        return feld
    }
    var ergebnis = nachher
    if nachher.protokoll != .jmap {
        ergebnis.imapHost = mitziehen(nachher.imapHost, "imap")
    }
    ergebnis.smtpHost = mitziehen(nachher.smtpHost, "smtp")
    return ergebnis
}

private func domain(_ adresse: String) -> String {
    guard let at = adresse.firstIndex(of: "@") else { return "" }
    return String(adresse[adresse.index(after: at)...]).trimmingCharacters(in: .whitespaces)
}

/// Das Formular als Entwurf für den Kern, oder `Fehler.Eingabe` mit dem Grund.
func entwurf(aus formular: Kontoformular) throws -> Kontoentwurf {
    if let grund = mangel(formular, passwortNoetig: true) { throw Fehler.Eingabe(grund: grund) }
    let adresse = formular.adresse.trimmingCharacters(in: .whitespaces)
    return Kontoentwurf(
        beschriftung: adresse,
        adresse: adresse,
        absendername: leerAlsNil(formular.absendername),
        protokoll: formular.protokoll,
        verbindung: try verbindung(formular, anmeldeart: .passwort),
        geheimnis: formular.passwort
    )
}

/// Die Änderung an einem bestehenden Konto. Ein leeres Passwort lässt das
/// gespeicherte stehen; die Anmeldeart bleibt die des Kontos.
func aenderung(aus formular: Kontoformular, beschriftung: String, anmeldeart: Anmeldeart) throws -> Kontoaenderung {
    if let grund = mangel(formular, passwortNoetig: false) { throw Fehler.Eingabe(grund: grund) }
    return Kontoaenderung(
        beschriftung: beschriftung.trimmingCharacters(in: .whitespaces),
        adresse: formular.adresse.trimmingCharacters(in: .whitespaces),
        absendername: leerAlsNil(formular.absendername),
        protokoll: formular.protokoll,
        verbindung: try verbindung(formular, anmeldeart: anmeldeart),
        geheimnis: formular.passwort.isEmpty ? nil : formular.passwort
    )
}

/// Das Formular aus den Einstellungen eines Kontos — ohne Passwort, das bleibt im Tresor.
func formular(aus einstellungen: Kontoeinstellungen) -> Kontoformular {
    let verbindung = einstellungen.verbindung
    return Kontoformular(
        protokoll: einstellungen.protokoll,
        adresse: einstellungen.adresse,
        absendername: einstellungen.absendername ?? "",
        passwort: "",
        benutzer: verbindung.benutzer == einstellungen.adresse ? "" : verbindung.benutzer,
        imapHost: verbindung.host,
        imapPort: String(verbindung.port),
        starttls: verbindung.verschluesselung == .starttls,
        smtpHost: verbindung.smtpHost ?? "",
        smtpPort: String(verbindung.smtpPort ?? smtpsPort)
    )
}

/// Der Wechsel zwischen IMAP und JMAP nimmt den Vorgabeport mit, solange
/// niemand einen eigenen eingetragen hat: 993 und 443. Ebenso die Vorbelegung
/// `imap.<domain>`: Sie geht beim Wechsel zu JMAP und kommt beim Wechsel
/// zurück in ein leeres Feld wieder.
func protokollWechseln(_ formular: Kontoformular, zu protokoll: Protokoll) -> Kontoformular {
    let alt = String(vorgabeport(formular.protokoll))
    let leerOderAlt = formular.imapPort.trimmingCharacters(in: .whitespaces).isEmpty || formular.imapPort == alt
    let vorbelegt = domain(formular.adresse).isEmpty ? "" : "imap.\(domain(formular.adresse))"
    var ergebnis = formular
    ergebnis.protokoll = protokoll
    ergebnis.imapPort = leerOderAlt ? String(vorgabeport(protokoll)) : formular.imapPort
    if protokoll == .jmap, formular.imapHost == vorbelegt {
        ergebnis.imapHost = ""
    } else if protokoll == .imap, formular.imapHost.trimmingCharacters(in: .whitespaces).isEmpty {
        ergebnis.imapHost = vorbelegt
    }
    return ergebnis
}

/// TLS oder STARTTLS beim Lesen. Steht im Portfeld noch der übliche Port der
/// anderen Art (993 / 143), wird er mitgetauscht — einen eigenen lässt die Wahl stehen.
func leseverschluesselungWaehlen(_ formular: Kontoformular, starttls: Bool) -> Kontoformular {
    let port = formular.imapPort.trimmingCharacters(in: .whitespaces)
    let ueblich = port.isEmpty || port == lesenTls || port == lesenStarttls
    var ergebnis = formular
    ergebnis.starttls = starttls
    if ueblich { ergebnis.imapPort = starttls ? lesenStarttls : lesenTls }
    return ergebnis
}

private func vorgabeport(_ protokoll: Protokoll) -> Int {
    protokoll == .jmap ? jmapPort : imapsPort
}

private func verbindung(_ formular: Kontoformular, anmeldeart: Anmeldeart) throws -> Verbindungsdaten {
    let jmap = formular.protokoll == .jmap
    let benutzer = formular.benutzer.trimmingCharacters(in: .whitespaces)
    let lesePort = try port(formular.imapPort, jmap ? "Server" : "Posteingang")
    var sendePort: UInt16?
    if !jmap { sendePort = try port(formular.smtpPort, "Postausgang") }
    return Verbindungsdaten(
        host: formular.imapHost.trimmingCharacters(in: .whitespaces),
        port: lesePort,
        benutzer: benutzer.isEmpty ? formular.adresse.trimmingCharacters(in: .whitespaces) : benutzer,
        verschluesselung: !jmap && formular.starttls ? .starttls : .tls,
        jmapSitzung: nil,
        anmeldeart: anmeldeart,
        anbieter: nil,
        // JMAP sendet über HTTP: Ein SMTP-Feld würde nur mitgespeichert, nie benutzt.
        smtpHost: jmap ? nil : leerAlsNil(formular.smtpHost),
        smtpPort: sendePort
    )
}

/// Was fehlt, damit es ein Entwurf wird — `nil`, wenn nichts.
private func mangel(_ formular: Kontoformular, passwortNoetig: Bool) -> String? {
    if !formular.adresse.contains("@") { return "Die Adresse braucht ein @." }
    if passwortNoetig, formular.passwort.isEmpty { return "Ohne Passwort geht es nicht." }
    if formular.imapHost.trimmingCharacters(in: .whitespaces).isEmpty { return "Ohne Server geht es nicht." }
    return nil
}

private func port(_ text: String, _ wofuer: String) throws -> UInt16 {
    guard let zahl = UInt16(text.trimmingCharacters(in: .whitespaces)), zahl > 0 else {
        throw Fehler.Eingabe(grund: "Der Port für den \(wofuer) ist keine Zahl zwischen 1 und 65535.")
    }
    return zahl
}

private func leerAlsNil(_ text: String) -> String? {
    let rein = text.trimmingCharacters(in: .whitespaces)
    return rein.isEmpty ? nil : rein
}
