import Observation
@preconcurrency import RustyMailKern

/// Ein Konto mit Passwort einrichten (IMAP+SMTP oder JMAP): erst prüfen
/// (anmelden, ohne etwas zu speichern), dann anlegen. Das Passwort geht einmal
/// an den Kern und liegt danach nur im Schlüsselbund.
@MainActor
@Observable
final class EinrichtenModell {
    private(set) var formular = Kontoformular()
    private(set) var laeuft = false
    var meldung: String?
    /// Angelegt: Die Oberfläche geht zum Postfach.
    private(set) var fertig = false
    /// Was zu „Mit Google/Microsoft“ zu sagen ist, oder `nil`.
    var anbieterHinweis: String?

    private let quelle: any KernQuelle

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    func aendern(_ aenderung: (inout Kontoformular) -> Void) {
        var neu = formular
        aenderung(&neu)
        formular = vorbelegen(vorher: formular, nachher: neu)
        meldung = nil
    }

    func protokollWaehlen(_ protokoll: Protokoll) {
        formular = protokollWechseln(formular, zu: protokoll)
    }

    func starttlsWaehlen(_ starttls: Bool) {
        formular = leseverschluesselungWaehlen(formular, starttls: starttls)
    }

    func anlegen() async {
        guard !laeuft else { return }
        let entwurf: Kontoentwurf
        do {
            entwurf = try RustyMail.entwurf(aus: formular)
        } catch {
            meldung = alsMeldung(error)
            return
        }
        laeuft = true
        defer { laeuft = false }
        do {
            let kern = try await quelle.kern()
            switch try await kern.entwurfPruefen(entwurf: entwurf, kontoId: nil) {
            case let .kaputt(grund), let .anmeldungNoetig(grund):
                meldung = grund
            case .gut, .wacklig, .unbekannt:
                _ = try await kern.kontoAnlegen(entwurf: entwurf)
                fertig = true
            }
        } catch {
            meldung = alsMeldung(error)
        }
    }

    /// Browser-Anmeldung gibt es auf iOS in dieser Runde nicht. Der Knopf fragt
    /// trotzdem den Kern: Ohne Registrierung lehnt er mit einem Satz für den
    /// Schirm ab. Hat diese Fassung eine, sagt die App, dass der Weg auf iOS
    /// noch fehlt, statt einen Browser zu öffnen, den sie nicht zurücknehmen kann.
    func mitAnbieter(_ anbieter: Anbieter) async {
        let name = anbieter == .google ? "Google" : "Microsoft"
        do {
            _ = try await quelle.kern().anmeldungBeginnen(
                anbieter: anbieter, umleitung: "de.rustymail.app:/anmeldung", kontoId: nil
            )
            anbieterHinweis = "Die Anmeldung über \(name) kommt auf dem iPhone in einem späteren Schritt. "
                + "Bis dahin geht es mit Server und Passwort — bei \(name) mit einem App-Passwort, "
                + "sofern das Konto es erlaubt."
        } catch {
            anbieterHinweis = alsMeldung(error)
        }
    }
}
