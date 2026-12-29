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
    /// What the new account is for (#12062). For both ways, password and browser.
    var area: AccountArea = .private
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
    private(set) var imBrowser: Provider?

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

    func protokollWaehlen(_ protokoll: MailProtocol) {
        formular = protokollWechseln(formular, zu: protokoll)
    }

    func starttlsWaehlen(_ starttls: Bool) {
        formular = leseverschluesselungWaehlen(formular, starttls: starttls)
    }

    func anlegen() async {
        guard !laeuft else { return }
        let entwurf: NewAccount
        do {
            entwurf = try RustyMail.entwurf(aus: formular)
        } catch {
            meldung = errorText(error)
            return
        }
        laeuft = true
        defer { laeuft = false }
        do {
            let kern = try await quelle.kern()
            switch try await kern.entwurfPruefen(entwurf: entwurf, kontoId: nil) {
            case let .broken(grund), let .loginRequired(grund):
                meldung = grund
            case .good, .degraded, .unknown:
                try await keepArea(of: kern.kontoAnlegen(entwurf: entwurf), in: kern)
                fertig = true
            }
        } catch {
            meldung = errorText(error)
        }
    }

    /// The core creates every account as private; only another choice is written.
    private func keepArea(of accountId: String, in core: any KernDienst) async throws {
        if area != .private { try await core.setAccountArea(accountId: accountId, area: area) }
    }

    /// „Mit Google“ / „Mit Microsoft“: Lauscher aufstellen, die Anmeldeseite
    /// über `browser` zeigen, auf die Rückkehr warten, dem Kern übergeben. Gab es
    /// das Konto schon, erneuert der Kern nur dessen Zugriff — so kommt auch ein
    /// Konto zurück, dessen Anmeldung abgelaufen ist.
    ///
    /// `browser` kehrt zurück, sobald die Seite auf ``Rueckkehr/adresse``
    /// weiterleitet; bricht der Mensch ab, wirft es `CancellationError` — dann
    /// gibt es keine Meldung.
    func mitAnbieter(_ anbieter: Provider, browser: @MainActor (URL) async throws -> Void) async {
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
            guard let seite = URL(string: beginn.address) else {
                anbieterMeldung = T.loginPageInvalidAddress
                return
            }
            let rueckkehr = Task { try await lauscher.warten(beginn) }
            do {
                try await browser(seite)
            } catch {
                lauscher.schliessen()
                _ = try? await rueckkehr.value
                if !(error is CancellationError) { anbieterMeldung = errorText(error) }
                return
            }
            // Zurück in der App heisst: Der Lauscher hat den Code schon oder
            // gleich. Bleibt er aus, wartet niemand eine Viertelstunde.
            let frist = Task {
                try await Task.sleep(for: .seconds(10))
                lauscher.schliessen()
            }
            defer { frist.cancel() }
            let result = try await kern.anmeldungAbschliessen(rueckkehr: rueckkehr.value)
            // An account that was there already keeps its area: this was only a new login.
            if result.new { try await keepArea(of: result.accountId, in: kern) }
            fertig = true
        } catch {
            anbieterMeldung = errorText(error)
        }
    }
}
