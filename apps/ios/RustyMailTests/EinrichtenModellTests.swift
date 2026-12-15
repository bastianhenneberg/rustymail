import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@MainActor
@Suite("Einrichten")
struct EinrichtenModellTests {
    let attrappe = Attrappe()

    @Test func kaputteVerbindungLegtNichtsAn() async {
        await attrappe.aendern { $0.befund = .kaputt(grund: "Zertifikat unbekannt") }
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
        #expect(await attrappe.angelegt.first?.adresse == "anna@example.org")
    }

    @Test func eingabefehlerFragtDenKernNicht() async {
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe))
        await modell.anlegen()
        #expect(modell.meldung == "Die Adresse braucht ein @.")
        #expect(await attrappe.aufrufe.isEmpty)
    }

    @Test func anbieterknopfZeigtDieAblehnungDesKerns() async {
        let modell = EinrichtenModell(quelle: FesteQuelle(attrappe: attrappe))
        await modell.mitAnbieter(.google)
        #expect(modell.anbieterHinweis?.contains("noch nicht eingerichtet") == true)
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
