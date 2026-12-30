import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@Suite("Kontoformular")
struct KontoformularTests {
    @Test func adresseBelegtServerVor() {
        let leer = Kontoformular()
        var neu = leer
        neu.adresse = "anna@example.org"
        let ergebnis = vorbelegen(vorher: leer, nachher: neu)
        #expect(ergebnis.imapHost == "imap.example.org")
        #expect(ergebnis.smtpHost == "smtp.example.org")
    }

    @Test func eigenerServerBleibtStehen() {
        var vorher = Kontoformular()
        vorher.adresse = "anna@example.org"
        vorher.imapHost = "mail.example.org"
        var nachher = vorher
        nachher.adresse = "anna@example.com"
        #expect(vorbelegen(vorher: vorher, nachher: nachher).imapHost == "mail.example.org")
    }

    @Test func vorbelegungZiehtMit() {
        var vorher = Kontoformular()
        vorher.adresse = "anna@example.org"
        vorher = vorbelegen(vorher: Kontoformular(), nachher: vorher)
        var nachher = vorher
        nachher.adresse = "anna@example.com"
        let ergebnis = vorbelegen(vorher: vorher, nachher: nachher)
        #expect(ergebnis.imapHost == "imap.example.com")
        #expect(ergebnis.smtpHost == "smtp.example.com")
    }

    @Test func jmapOhneVorbelegung() {
        var vorher = Kontoformular()
        vorher.protokoll = .jmap
        var nachher = vorher
        nachher.adresse = "anna@example.org"
        #expect(vorbelegen(vorher: vorher, nachher: nachher).imapHost == "")
    }

    @Test(arguments: [
        ("annaexample.org", "geheim", "imap.x", "Die Adresse braucht ein @."),
        ("anna@example.org", "", "imap.x", "Ohne Passwort geht es nicht."),
        ("anna@example.org", "geheim", " ", "Ohne Server geht es nicht."),
    ])
    func mangelWirdGenannt(adresse: String, passwort: String, server: String, grund: String) {
        var formular = Kontoformular()
        formular.adresse = adresse
        formular.passwort = passwort
        formular.imapHost = server
        #expect(throws: CoreError.InvalidInput(reason: grund)) { try entwurf(aus: formular) }
    }

    @Test func portMussEineZahlSein() {
        var formular = gueltig()
        formular.imapPort = "abc"
        #expect(throws: CoreError.InvalidInput(reason: "Der Port für den Posteingang ist keine Zahl zwischen 1 und 65535.")) {
            try entwurf(aus: formular)
        }
    }

    @Test func entwurfMitAdresseAlsBenutzer() throws {
        let entwurf = try entwurf(aus: gueltig())
        #expect(entwurf.connection.username == "anna@example.org")
        #expect(entwurf.connection.port == 993)
        #expect(entwurf.connection.smtpHost == "smtp.example.org")
        #expect(entwurf.connection.smtpPort == 465)
        #expect(entwurf.connection.tlsMode == .tls)
        #expect(entwurf.senderName == nil)
    }

    @Test func jmapOhneSmtp() throws {
        var formular = protokollWechseln(gueltig(), zu: .jmap)
        formular.imapHost = "jmap.example.org"
        let entwurf = try entwurf(aus: formular)
        #expect(entwurf.connection.port == 443)
        #expect(entwurf.connection.smtpHost == nil)
        #expect(entwurf.connection.smtpPort == nil)
    }

    @Test func protokollWechselNimmtVorgabenMit() {
        let jmap = protokollWechseln(gueltig(), zu: .jmap)
        #expect(jmap.imapPort == "443")
        #expect(jmap.imapHost == "")
        let zurueck = protokollWechseln(jmap, zu: .imap)
        #expect(zurueck.imapPort == "993")
        #expect(zurueck.imapHost == "imap.example.org")
    }

    @Test func starttlsTauschtNurDenUeblichenPort() {
        #expect(leseverschluesselungWaehlen(gueltig(), starttls: true).imapPort == "143")
        var eigen = gueltig()
        eigen.imapPort = "3993"
        let ergebnis = leseverschluesselungWaehlen(eigen, starttls: true)
        #expect(ergebnis.imapPort == "3993")
        #expect(ergebnis.starttls)
    }

    @Test func formularAusEinstellungen() throws {
        let einstellungen = AccountSettings(
            id: "k", label: "Arbeit", address: "anna@example.org", senderName: "Anna",
            protocol: .imap,
            connection: try entwurf(aus: gueltig()).connection,
            signature: nil, area: .private
        )
        let formular = formular(aus: einstellungen)
        #expect(formular.benutzer == "")
        #expect(formular.passwort == "")
        #expect(formular.absendername == "Anna")
        #expect(formular.smtpPort == "465")
    }

    @Test func leeresPasswortLaesstDasGespeicherte() throws {
        var formular = gueltig()
        formular.passwort = ""
        let aenderung = try aenderung(aus: formular, beschriftung: " Arbeit ", anmeldeart: .password)
        #expect(aenderung.secret == nil)
        #expect(aenderung.label == "Arbeit")
    }

    private func gueltig() -> Kontoformular {
        var formular = vorbelegen(vorher: Kontoformular(), nachher: Kontoformular(adresse: "anna@example.org"))
        formular.passwort = "geheim"
        return formular
    }
}
