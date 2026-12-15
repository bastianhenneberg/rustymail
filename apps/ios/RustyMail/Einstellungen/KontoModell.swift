import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Ein Konto bearbeiten: Name, Server, Passwort (leer: bleibt), Signatur —
/// oder es entfernen. Ein anderer Server leert im Kern den Bestand des Kontos.
@MainActor
@Observable
final class KontoModell {
    enum Fertig: Equatable { case gespeichert, entfernt }

    /// `nil`, solange die Einstellungen kommen.
    private(set) var formular: Kontoformular?
    var beschriftung = ""
    /// Klartext, wie auf dem Desktop; Bilder und HTML kommen später.
    var signatur = ""
    /// Browser-Anmeldung: Server und Passwort sind dann nicht zu ändern.
    private(set) var browseranmeldung = false
    private(set) var laeuft = false
    var meldung: String?
    private(set) var fertig: Fertig?

    let kontoId: String
    private let quelle: any KernQuelle
    private var anmeldeart: Anmeldeart = .passwort

    init(quelle: any KernQuelle, kontoId: String) {
        self.quelle = quelle
        self.kontoId = kontoId
    }

    func laden() async {
        guard formular == nil else { return }
        do {
            let einstellungen = try await quelle.kern().kontoEinstellungen(kontoId: kontoId)
            anmeldeart = einstellungen.verbindung.anmeldeart
            formular = RustyMail.formular(aus: einstellungen)
            beschriftung = einstellungen.beschriftung
            signatur = einstellungen.signatur ?? ""
            browseranmeldung = einstellungen.verbindung.anbieter != nil
        } catch {
            meldung = alsMeldung(error)
        }
    }

    func aendern(_ aenderung: (inout Kontoformular) -> Void) {
        guard var neu = formular else { return }
        aenderung(&neu)
        formular = neu
        meldung = nil
    }

    func speichern() async {
        guard let formular, !laeuft else { return }
        let aenderung: Kontoaenderung
        do {
            aenderung = try RustyMail.aenderung(aus: formular, beschriftung: beschriftung, anmeldeart: anmeldeart)
        } catch {
            meldung = alsMeldung(error)
            return
        }
        laeuft = true
        defer { laeuft = false }
        do {
            let kern = try await quelle.kern()
            try await kern.kontoBearbeiten(kontoId: kontoId, aenderung: aenderung)
            let text = signatur.trimmingCharacters(in: .whitespacesAndNewlines)
            try await kern.signaturSetzen(kontoId: kontoId, signatur: text.isEmpty ? nil : signatur)
            fertig = .gespeichert
        } catch {
            meldung = alsMeldung(error)
        }
    }

    func entfernen() async {
        laeuft = true
        defer { laeuft = false }
        do {
            try await quelle.kern().kontoEntfernen(kontoId: kontoId)
            fertig = .entfernt
        } catch {
            meldung = alsMeldung(error)
        }
    }
}
