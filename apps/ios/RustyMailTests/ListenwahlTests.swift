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
                ordner("k/INBOX", .inbox, "Posteingang"), ordner("k/Archiv", .archive, "Archiv"), ordner("k/Drafts", .drafts, "Entwürfe"),
            ]
            $0.ordnerJeKonto["l"] = [ordner("l/INBOX", .inbox, "Posteingang")]
            $0.zeilenJeOrdner["k/INBOX"] = [
                zeile("neu", am: 3_000), zeile("mitte", am: 2_000, ungelesen: true, anhang: true), zeile("alt", am: 1_000, markiert: true),
            ]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.label })
        await modell.laden()
        return modell
    }

    private func kennungen(_ modell: PostfachModell) -> [String] { modell.zeilen.map(\.threadId) }

    @Test(arguments: [(ListFilter.unread, ["mitte"]), (.flagged, ["alt"]), (.withAttachment, ["mitte"])])
    func derKernFiltert(filter: ListFilter, bleibt: [String]) async {
        let modell = await eingerichtet()
        await modell.filtern(filter)
        #expect(modell.filter == filter)
        #expect(!modell.listeInVorgabe)
        #expect(kennungen(modell) == bleibt)
        // Das X am Chip.
        await modell.filtern(.all)
        #expect(modell.listeInVorgabe)
        #expect(kennungen(modell) == ["neu", "mitte", "alt"])
    }

    @Test func derFilterGiltBeimBlaetternUndFuerNeuePost() async {
        await attrappe.aendern {
            $0.weitereMarke = "m"
            $0.folgeseite = [zeile("frueher", ungelesen: true)]
        }
        let modell = await eingerichtet()
        await modell.filtern(.unread)
        await modell.mehr()
        #expect(await attrappe.gefragt.last == Listenfrage(filter: .unread, marke: "m"))
        #expect(kennungen(modell) == ["mitte", "frueher"])
        await modell.verarbeiten(.syncFinished(accountId: "k", folderId: "k/INBOX", newOnes: 1, changed: true))
        #expect(await attrappe.gefragt.last == Listenfrage(filter: .unread))
    }

    @Test func derFilterEndetBeimOrdnerwechsel() async {
        let modell = await eingerichtet()
        await modell.filtern(.flagged)
        await modell.ordnerWaehlen("k/Archiv")
        #expect(modell.filter == .all)
        #expect(await attrappe.gefragt.last?.filter == .all)
        await modell.filtern(.unread)
        await modell.kontoWaehlen("l")
        #expect(modell.filter == .all)
        #expect(await attrappe.gefragt.last?.filter == .all)
    }

    @Test func dieSortierungGehoertDemOrdner() async {
        let modell = await eingerichtet()
        await modell.sortieren(.oldestFirst)
        #expect(await attrappe.sortierungen == ["k/INBOX": .oldestFirst])
        // Gelesen wurde erst nach dem Merken.
        #expect(await attrappe.gefragt.last?.sortierung == .oldestFirst)
        #expect(kennungen(modell) == ["alt", "mitte", "neu"])
        await modell.ordnerWaehlen("k/Archiv")
        #expect(modell.sortierung == .newestFirst)
        await modell.ordnerWaehlen("k/INBOX")
        #expect(modell.sortierung == .oldestFirst)
        #expect(kennungen(modell) == ["alt", "mitte", "neu"])
    }

    @Test func dasXAmSortierchipSetztDenOrdnerZurueckUndLaesstDenFilter() async {
        let modell = await eingerichtet()
        await modell.filtern(.unread)
        await modell.sortieren(.sender)
        await modell.sortieren(.newestFirst)
        #expect(await attrappe.sortierungen["k/INBOX"] == .newestFirst)
        #expect(modell.sortierung == .newestFirst)
        #expect(modell.filter == .unread)
    }

    @Test func scheitertDasMerkenGiltDieAlteSortierung() async {
        let modell = await eingerichtet()
        await attrappe.aendern { $0.fehler["sortierungSetzen"] = .Store(reason: "voll") }
        await modell.sortieren(.oldestFirst)
        #expect(modell.sortierung == .newestFirst)
        #expect(modell.meldung?.contains("voll") == true)
    }

    /// Eine geänderte Zeile würde sonst nach der Zeit eingereiht, ungefiltert.
    @Test func geaenderteZeilenOrdnetDerKernEin() async {
        let modell = await eingerichtet()
        await modell.sortieren(.oldestFirst)
        await modell.filtern(.unread)
        await modell.verarbeiten(.rowsChanged(folderId: "k/INBOX", rows: [zeile("fremd", am: 9_000)]))
        #expect(kennungen(modell) == ["mitte"])
    }

    /// Langsam gelesen, inzwischen anders gewählt: Die alte Antwort zählt nicht mehr.
    @Test func eineUeberholteAntwortWirdVerworfen() async {
        let modell = await eingerichtet()
        await modell.vorladenAbwarten()
        await attrappe.aendern { $0.listeAnhalten = true }
        let langsam = Task { await modell.filtern(.flagged) }
        while await !attrappe.haelt { await Task.yield() }
        await modell.filtern(.unread)
        await attrappe.weiterlesen()
        await langsam.value
        #expect(modell.filter == .unread)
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
        await modell.sortieren(.sender)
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
        #expect([ListFilter.all, .unread, .flagged, .withAttachment].map(filterName) == ["Alle", "Ungelesen", "Markiert", "Mit Anhang"])
    }

    @Test func leeresErgebnisNenntFilterUndOrdner() {
        #expect(leerHinweis(filter: .unread, ordner: "Archiv") == "Keine ungelesenen Mails in Archiv")
        #expect(leerHinweis(filter: .flagged, ordner: nil) == "Keine markierten Mails in diesem Ordner")
        #expect(leerHinweis(filter: .withAttachment, ordner: "Archiv") == "Keine Mails mit Anhang in Archiv")
        #expect(leerHinweis(filter: .all, ordner: "Archiv") == "Keine Gespräche")
    }
}
