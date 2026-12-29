import Foundation
import Synchronization
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@MainActor
@Suite("Einrichten")
struct EinrichtenModellTests {
    let attrappe = Attrappe()

    @Test func kaputteVerbindungLegtNichtsAn() async {
        await attrappe.aendern { $0.befund = .broken(reason: "Zertifikat unbekannt") }
        let modell = ausgefuellt()
        await modell.anlegen()
        #expect(modell.meldung == "Zertifikat unbekannt")
        #expect(!modell.fertig)
        #expect(await attrappe.angelegt.isEmpty)
    }

    @Test func guteVerbindungLegtAn() async {
        let modell = ausgefuellt()
        await modell.anlegen()
        #expect(modell.fertig)
        #expect(await attrappe.angelegt.first?.address == "anna@example.org")
    }

    /// Private is chosen from the start and what the core stores anyway;
    /// business goes to the new account.
    @Test func chosenAreaGoesToTheNewAccount() async {
        let asIs = ausgefuellt()
        #expect(asIs.area == .private)
        await asIs.anlegen()
        #expect(asIs.fertig)
        #expect(await attrappe.areas.isEmpty)

        let business = ausgefuellt()
        business.area = .business
        await business.anlegen()
        #expect(business.fertig)
        let areas = await attrappe.areas
        #expect(areas.map(\.accountId) == ["neu"])
        #expect(areas.map(\.area) == [.business])
    }

    /// Logging in again to an account that is there must not move it to another area.
    @Test func browserLoginSetsTheAreaOfANewAccountOnly() async {
        for new in [false, true] {
            await attrappe.aendern { $0.newAccount = new }
            let listener = LauscherAttrappe()
            let setup = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe), lauscher: { listener })
            setup.area = .business
            await setup.mitAnbieter(.google) { _ in listener.zurueckkommen("http://127.0.0.1:4711/?code=c&state=z") }
            #expect(setup.fertig)
            #expect(await attrappe.areas.map(\.area) == (new ? [.business] : []))
        }
    }

    @Test func eingabefehlerFragtDenKernNicht() async {
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe))
        await modell.anlegen()
        #expect(modell.meldung == "Die Adresse braucht ein @.")
        #expect(await attrappe.aufrufe.isEmpty)
    }

    @Test func anbieterknopfZeigtDieAblehnungDesKerns() async {
        await attrappe.aendern {
            $0.fehler["anmeldungBeginnen"] = .InvalidInput(reason: "RustyMail ist bei Google noch nicht registriert.")
        }
        let lauscher = LauscherAttrappe()
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe), lauscher: { lauscher })
        await modell.mitAnbieter(.google) { _ in Issue.record("ohne Anmeldung kein Browser") }
        #expect(modell.anbieterMeldung == "RustyMail ist bei Google noch nicht registriert.")
        #expect(modell.meldung == nil, "nicht unten beim Passwort-Formular")
        #expect(modell.imBrowser == nil)
        #expect(lauscher.geschlossen > 0, "der Port ist wieder frei")
    }

    @Test func mitDerRueckkehrAusDemBrowserStehtDasKonto() async {
        let lauscher = LauscherAttrappe()
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe), lauscher: { lauscher })
        var gezeigt: [URL] = []
        await modell.mitAnbieter(.microsoft) { seite in
            gezeigt.append(seite)
            #expect(modell.imBrowser == .microsoft)
            // Der Browser folgt der Umleitung zum Lauscher.
            lauscher.zurueckkommen("http://127.0.0.1:4711/?code=c&state=z")
        }
        #expect(gezeigt == [URL(string: "https://anbieter.example/anmelden?state=z")])
        let begonnen = await attrappe.begonnen
        #expect(begonnen.map { $0.anbieter } == [.microsoft])
        #expect(begonnen.map { $0.umleitung } == ["http://localhost:4711"])
        #expect(await attrappe.abgeschlossen == ["http://127.0.0.1:4711/?code=c&state=z"])
        #expect(modell.fertig)
        #expect(modell.meldung == nil)
        #expect(modell.imBrowser == nil)
        #expect(lauscher.geschlossen > 0)
    }

    @Test func abbrechenImBrowserSagtNichtsUndGibtDenPortFrei() async {
        let lauscher = LauscherAttrappe()
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe), lauscher: { lauscher })
        await modell.mitAnbieter(.google) { _ in throw CancellationError() }
        #expect(!modell.fertig)
        #expect(modell.anbieterMeldung == nil)
        #expect(modell.imBrowser == nil)
        #expect(await attrappe.abgeschlossen.isEmpty)
        #expect(lauscher.geschlossen > 0)
    }

    private func ausgefuellt() -> EinrichtenModell {
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe))
        modell.aendern {
            $0.adresse = "anna@example.org"
            $0.passwort = "geheim"
        }
        return modell
    }
}

/// Der Lauscher ohne Port: `zurueckkommen` spielt den Browser, `schliessen`
/// beendet das Warten wie im Kern.
final class LauscherAttrappe: Lauscher {
    private struct Stand {
        var rueckkehr: String?
        var geschlossen = 0
    }

    private let stand = Mutex(Stand())

    var geschlossen: Int {
        stand.withLock { $0.geschlossen }
    }

    func zurueckkommen(_ adresse: String) {
        stand.withLock { $0.rueckkehr = adresse }
    }

    func umleitung(_ anbieter: Provider) -> String {
        anbieter == .google ? "http://127.0.0.1:4711" : "http://localhost:4711"
    }

    func warten(_ anmeldung: BrowserLogin) async throws -> String {
        while true {
            let jetzt = stand.withLock { $0 }
            if let rueckkehr = jetzt.rueckkehr { return rueckkehr }
            if jetzt.geschlossen > 0 { throw CoreError.InvalidInput(reason: "Die Anmeldung wurde abgebrochen.") }
            try await Task.sleep(for: .milliseconds(5))
        }
    }

    func schliessen() {
        stand.withLock { $0.geschlossen += 1 }
    }
}
