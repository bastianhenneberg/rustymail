import Foundation
@preconcurrency import RustyMailKern

/// Was im Formular steht. Ports als Text, so wie getippt. Bei JMAP ist
/// `imapHost` der Server und `imapPort` sein Port; SMTP gibt es dort nicht.
///
/// Die Regeln hier sind dieselben wie in der Android-App
/// (`EinrichtenViewModel.kt`, `Leseverschluesselung.kt`) und auf dem Desktop.
struct Kontoformular: Equatable, Sendable {
    var protokoll: MailProtocol = .imap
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
func entwurf(aus formular: Kontoformular) throws -> NewAccount {
    if let grund = mangel(formular, passwortNoetig: true) { throw CoreError.InvalidInput(reason: grund) }
    let adresse = formular.adresse.trimmingCharacters(in: .whitespaces)
    return NewAccount(
        label: adresse,
        address: adresse,
        senderName: leerAlsNil(formular.absendername),
        protocol: formular.protokoll,
        connection: try verbindung(formular, anmeldeart: .password),
        secret: formular.passwort
    )
}

/// Die Änderung an einem bestehenden Konto. Ein leeres Passwort lässt das
/// gespeicherte stehen; die Anmeldeart bleibt die des Kontos.
func aenderung(aus formular: Kontoformular, beschriftung: String, anmeldeart: AuthMethod) throws -> AccountChange {
    if let grund = mangel(formular, passwortNoetig: false) { throw CoreError.InvalidInput(reason: grund) }
    return AccountChange(
        label: beschriftung.trimmingCharacters(in: .whitespaces),
        address: formular.adresse.trimmingCharacters(in: .whitespaces),
        senderName: leerAlsNil(formular.absendername),
        protocol: formular.protokoll,
        connection: try verbindung(formular, anmeldeart: anmeldeart),
        secret: formular.passwort.isEmpty ? nil : formular.passwort
    )
}

/// Das Formular aus den Einstellungen eines Kontos — ohne Passwort, das bleibt im Tresor.
func formular(aus einstellungen: AccountSettings) -> Kontoformular {
    let verbindung = einstellungen.connection
    return Kontoformular(
        protokoll: einstellungen.protocol,
        adresse: einstellungen.address,
        absendername: einstellungen.senderName ?? "",
        passwort: "",
        benutzer: verbindung.username == einstellungen.address ? "" : verbindung.username,
        imapHost: verbindung.host,
        imapPort: String(verbindung.port),
        starttls: verbindung.tlsMode == .starttls,
        smtpHost: verbindung.smtpHost ?? "",
        smtpPort: String(verbindung.smtpPort ?? smtpsPort)
    )
}

/// Der Wechsel zwischen IMAP und JMAP nimmt den Vorgabeport mit, solange
/// niemand einen eigenen eingetragen hat: 993 und 443. Ebenso die Vorbelegung
/// `imap.<domain>`: Sie geht beim Wechsel zu JMAP und kommt beim Wechsel
/// zurück in ein leeres Feld wieder.
func protokollWechseln(_ formular: Kontoformular, zu protokoll: MailProtocol) -> Kontoformular {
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

private func vorgabeport(_ protokoll: MailProtocol) -> Int {
    protokoll == .jmap ? jmapPort : imapsPort
}

private func verbindung(_ formular: Kontoformular, anmeldeart: AuthMethod) throws -> ConnectionSettings {
    let jmap = formular.protokoll == .jmap
    let benutzer = formular.benutzer.trimmingCharacters(in: .whitespaces)
    let lesePort = try port(formular.imapPort, jmap ? "Server" : "Posteingang")
    var sendePort: UInt16?
    if !jmap { sendePort = try port(formular.smtpPort, "Postausgang") }
    return ConnectionSettings(
        host: formular.imapHost.trimmingCharacters(in: .whitespaces),
        port: lesePort,
        username: benutzer.isEmpty ? formular.adresse.trimmingCharacters(in: .whitespaces) : benutzer,
        tlsMode: !jmap && formular.starttls ? .starttls : .tls,
        jmapSession: nil,
        authMethod: anmeldeart,
        provider: nil,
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
        throw CoreError.InvalidInput(reason: "Der Port für den \(wofuer) ist keine Zahl zwischen 1 und 65535.")
    }
    return zahl
}

private func leerAlsNil(_ text: String) -> String? {
    let rein = text.trimmingCharacters(in: .whitespaces)
    return rein.isEmpty ? nil : rein
}
