import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Filter und Sortierung der Mailliste (#11672). Gerechnet wird im Kern; hier
/// zählt, was gefragt, gezeigt und wann es vergessen wird.
@MainActor
@Suite("Listenwahl")
struct ListenwahlTests {
    let attrappe = Attrappe()

    private func eingerichtet() async -> PostfachModell {
        await attrappe.aendern {
            $0.kontenListe = [konto("k"), konto("l")]
            $0.ordnerJeKonto["k"] = [
                ordner("k/INBOX", .eingang, "Posteingang"), ordner("k/Archiv", .archiv, "Archiv"), ordner("k/Drafts", .entwuerfe, "Entwürfe"),
            ]
            $0.ordnerJeKonto["l"] = [ordner("l/INBOX", .eingang, "Posteingang")]
            $0.zeilenJeOrdner["k/INBOX"] = [
                zeile("neu", am: 3_000), zeile("mitte", am: 2_000, ungelesen: true, anhang: true), zeile("alt", am: 1_000, markiert: true),
            ]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.beschriftung })
        await modell.laden()
        return modell
    }

    private func kennungen(_ modell: PostfachModell) -> [String] { modell.zeilen.map(\.threadId) }

    @Test(arguments: [(Listenfilter.ungelesen, ["mitte"]), (.markiert, ["alt"]), (.mitAnhang, ["mitte"])])
    func derKernFiltert(filter: Listenfilter, bleibt: [String]) async {
        let modell = await eingerichtet()
        await modell.filtern(filter)
        #expect(modell.filter == filter)
        #expect(!modell.listeInVorgabe)
        #expect(kennungen(modell) == bleibt)
        // Das X am Chip.
        await modell.filtern(.alle)
        #expect(modell.listeInVorgabe)
        #expect(kennungen(modell) == ["neu", "mitte", "alt"])
    }

    @Test func derFilterGiltBeimBlaetternUndFuerNeuePost() async {
        await attrappe.aendern {
            $0.weitereMarke = "m"
            $0.folgeseite = [zeile("frueher", ungelesen: true)]
        }
        let modell = await eingerichtet()
        await modell.filtern(.ungelesen)
        await modell.mehr()
        #expect(await attrappe.gefragt.last == Listenfrage(filter: .ungelesen, marke: "m"))
        #expect(kennungen(modell) == ["mitte", "frueher"])
        await modell.verarbeiten(.abgleichFertig(kontoId: "k", ordnerId: "k/INBOX", neue: 1, geaendert: true))
        #expect(await attrappe.gefragt.last == Listenfrage(filter: .ungelesen))
    }

    @Test func derFilterEndetBeimOrdnerwechsel() async {
        let modell = await eingerichtet()
        await modell.filtern(.markiert)
        await modell.ordnerWaehlen("k/Archiv")
        #expect(modell.filter == .alle)
        #expect(await attrappe.gefragt.last?.filter == .alle)
        await modell.filtern(.ungelesen)
        await modell.kontoWaehlen("l")
        #expect(modell.filter == .alle)
        #expect(await attrappe.gefragt.last?.filter == .alle)
    }

    @Test func dieSortierungGehoertDemOrdner() async {
        let modell = await eingerichtet()
        await modell.sortieren(.aeltesteZuerst)
        #expect(await attrappe.sortierungen == ["k/INBOX": .aeltesteZuerst])
        // Gelesen wurde erst nach dem Merken.
        #expect(await attrappe.gefragt.last?.sortierung == .aeltesteZuerst)
        #expect(kennungen(modell) == ["alt", "mitte", "neu"])
        await modell.ordnerWaehlen("k/Archiv")
        #expect(modell.sortierung == .neuesteZuerst)
        await modell.ordnerWaehlen("k/INBOX")
        #expect(modell.sortierung == .aeltesteZuerst)
        #expect(kennungen(modell) == ["alt", "mitte", "neu"])
    }

    @Test func dasXAmSortierchipSetztDenOrdnerZurueckUndLaesstDenFilter() async {
        let modell = await eingerichtet()
        await modell.filtern(.ungelesen)
        await modell.sortieren(.absender)
        await modell.sortieren(.neuesteZuerst)
        #expect(await attrappe.sortierungen["k/INBOX"] == .neuesteZuerst)
        #expect(modell.sortierung == .neuesteZuerst)
        #expect(modell.filter == .ungelesen)
    }

    @Test func scheitertDasMerkenGiltDieAlteSortierung() async {
        let modell = await eingerichtet()
        await attrappe.aendern { $0.fehler["sortierungSetzen"] = .Speicher(grund: "voll") }
        await modell.sortieren(.aeltesteZuerst)
        #expect(modell.sortierung == .neuesteZuerst)
        #expect(modell.meldung?.contains("voll") == true)
    }

    /// Eine geänderte Zeile würde sonst nach der Zeit eingereiht, ungefiltert.
    @Test func geaenderteZeilenOrdnetDerKernEin() async {
        let modell = await eingerichtet()
        await modell.sortieren(.aeltesteZuerst)
        await modell.filtern(.ungelesen)
        await modell.verarbeiten(.zeilenGeaendert(ordnerId: "k/INBOX", zeilen: [zeile("fremd", am: 9_000)]))
        #expect(kennungen(modell) == ["mitte"])
    }

    /// Langsam gelesen, inzwischen anders gewählt: Die alte Antwort zählt nicht mehr.
    @Test func eineUeberholteAntwortWirdVerworfen() async {
        let modell = await eingerichtet()
        await modell.vorladenAbwarten()
        await attrappe.aendern { $0.listeAnhalten = true }
        let langsam = Task { await modell.filtern(.markiert) }
        while await !attrappe.haelt { await Task.yield() }
        await modell.filtern(.ungelesen)
        await attrappe.weiterlesen()
        await langsam.value
        #expect(modell.filter == .ungelesen)
        #expect(kennungen(modell) == ["mitte"])
    }

    /// Nach weitem Blättern beginnt eine neue Wahl mit der ersten Seite, oben.
    @Test func eineNeueWahlBeginntVonVorn() async {
        let modell = await eingerichtet()
        await modell.vorladenAbwarten()
        await attrappe.aendern { $0.zeilenJeOrdner["k/INBOX"] = (0..<80).map { zeile("\($0)") } }
        await modell.neuLesen()
        let vorher = modell.gezeigterStand
        await modell.neuLesen()
        #expect(await attrappe.gefragt.last?.anzahl == 80)
        #expect(modell.gezeigterStand == vorher)
        await modell.sortieren(.absender)
        #expect(await attrappe.gefragt.last?.anzahl == PostfachModell.seite)
        #expect(modell.gezeigterStand != vorher)
    }

    @Test func sagtObAeltereFehlenKoennen() async {
        await attrappe.aendern { $0.aeltereBeimServer = true }
        let modell = await eingerichtet()
        #expect(modell.aeltereBeimServer)
        await attrappe.aendern { $0.aeltereBeimServer = false }
        await modell.ordnerWaehlen("k/Archiv")
        #expect(!modell.aeltereBeimServer)
    }

    @Test func entwuerfeHabenKeineWahl() async {
        let modell = await eingerichtet()
        #expect(modell.listeWaehlbar)
        await modell.ordnerWaehlen("k/Drafts")
        #expect(!modell.listeWaehlbar)
    }

    @Test func jederFilterHatSeinenNamen() {
        #expect([Listenfilter.alle, .ungelesen, .markiert, .mitAnhang].map(filterName) == ["Alle", "Ungelesen", "Markiert", "Mit Anhang"])
    }

    @Test func leeresErgebnisNenntFilterUndOrdner() {
        #expect(leerHinweis(filter: .ungelesen, ordner: "Archiv") == "Keine ungelesenen Mails in Archiv")
        #expect(leerHinweis(filter: .markiert, ordner: nil) == "Keine markierten Mails in diesem Ordner")
        #expect(leerHinweis(filter: .mitAnhang, ordner: "Archiv") == "Keine Mails mit Anhang in Archiv")
        #expect(leerHinweis(filter: .alle, ordner: "Archiv") == "Keine Gespräche")
    }
}
