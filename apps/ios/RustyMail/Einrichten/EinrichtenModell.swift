import Foundation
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
    /// Was bei der Anmeldung im Browser schiefging. Eigenes Feld, weil es unter
    /// den Anbieter-Knöpfen steht: `meldung` steht unten beim Passwort-Formular,
    /// nach der Rückkehr aus dem Browser weit außer Sicht (so auf Android im
    /// Emulator gesehen; das Formular ist hier gleich gebaut).
    private(set) var anbieterMeldung: String?

    /// Die Anmeldung im Browser läuft gerade bei diesem Anbieter.
    private(set) var imBrowser: Anbieter?

    private let quelle: any KernQuelle
    private let lauscher: @Sendable () async throws -> any Lauscher

    init(
        quelle: any KernQuelle,
        lauscher: @escaping @Sendable () async throws -> any Lauscher = { try await RustLauscher.oeffnen() }
    ) {
        self.quelle = quelle
        self.lauscher = lauscher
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

    /// „Mit Google“ / „Mit Microsoft“: Lauscher aufstellen, die Anmeldeseite
    /// über `browser` zeigen, auf die Rückkehr warten, dem Kern übergeben. Gab es
    /// das Konto schon, erneuert der Kern nur dessen Zugriff — so kommt auch ein
    /// Konto zurück, dessen Anmeldung abgelaufen ist.
    ///
    /// `browser` kehrt zurück, sobald die Seite auf ``Rueckkehr/adresse``
    /// weiterleitet; bricht der Mensch ab, wirft es `CancellationError` — dann
    /// gibt es keine Meldung.
    func mitAnbieter(_ anbieter: Anbieter, browser: @MainActor (URL) async throws -> Void) async {
        guard imBrowser == nil, !laeuft else { return }
        imBrowser = anbieter
        anbieterMeldung = nil
        defer { imBrowser = nil }
        do {
            let kern = try await quelle.kern()
            let lauscher = try await self.lauscher()
            defer { lauscher.schliessen() }
            let beginn = try await kern.anmeldungBeginnen(
                anbieter: anbieter, umleitung: lauscher.umleitung(anbieter), kontoId: nil
            )
            guard let seite = URL(string: beginn.adresse) else {
                anbieterMeldung = "Die Anmeldeseite hat keine gültige Adresse."
                return
            }
            let rueckkehr = Task { try await lauscher.warten(beginn) }
            do {
                try await browser(seite)
            } catch {
                lauscher.schliessen()
                _ = try? await rueckkehr.value
                if !(error is CancellationError) { anbieterMeldung = alsMeldung(error) }
                return
            }
            // Zurück in der App heisst: Der Lauscher hat den Code schon oder
            // gleich. Bleibt er aus, wartet niemand eine Viertelstunde.
            let frist = Task {
                try await Task.sleep(for: .seconds(10))
                lauscher.schliessen()
            }
            defer { frist.cancel() }
            _ = try await kern.anmeldungAbschliessen(rueckkehr: rueckkehr.value)
            fertig = true
        } catch {
            anbieterMeldung = alsMeldung(error)
        }
    }
}
