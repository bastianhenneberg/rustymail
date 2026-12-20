import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Bis zur ältesten Mail des Ordners (#11675): erst aus dem Bestand, dann vom Server.
@MainActor
@Suite("Nachholen")
struct NachholenTests {
    let attrappe = Attrappe()

    private func mails(_ nummern: ClosedRange<Int>) -> [ThreadZeile] {
        nummern.map { zeile("\($0)", am: Int64(100_000 - $0)) }
    }

    /// `hier` Mails auf dem Gerät, dahinter die Schübe beim Server.
    private func eingerichtet(hier: Int, schuebe: [[ThreadZeile]]) async -> PostfachModell {
        let bestand = mails(1...hier)
        await attrappe.aendern {
            $0.kontenListe = [konto("k")]
            $0.ordnerJeKonto["k"] = [
                ordner("k/INBOX", .eingang, "Posteingang"), ordner("k/Sent", .gesendet, "Gesendet"), ordner("k/Drafts", .entwuerfe, "Entwürfe"),
            ]
            $0.zeilenJeOrdner["k/INBOX"] = bestand
            $0.zeilenJeOrdner["k/Sent"] = bestand
            $0.zeilenJeOrdner["k/Drafts"] = bestand
            $0.seitenweise = true
            $0.schuebe = schuebe
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.beschriftung })
        await modell.laden()
        await modell.vorladenAbwarten()
        return modell
    }

    private func nachgeholt() async -> Int { await attrappe.aufrufe.count { $0 == "aeltereNachholen" } }

    private func kennungen(_ modell: PostfachModell) -> [String] { modell.zeilen.map(\.threadId) }

    private func nummern(_ bereich: ClosedRange<Int>) -> [String] { bereich.map(String.init) }

    @Test func bisZurAeltestenLueckenlosUndOhneDoppelte() async {
        let modell = await eingerichtet(hier: 200, schuebe: [mails(201...400), mails(401...450)])
        #expect(modell.zeilen.count == 50)
        #expect(modell.listenende == .blaettert)
        var schritte = 0
        while modell.listenende != .alles, schritte < 50 {
            await modell.mehr()
            schritte += 1
        }
        #expect(kennungen(modell) == nummern(1...450))
        #expect(await nachgeholt() == 2)
        await modell.mehr()
        #expect(await nachgeholt() == 2, "Am Ende wird nicht mehr gefragt")
    }

    /// Die Ladezeile steht, solange geholt wird, und niemand holt doppelt.
    @Test func einLaufendesNachholenWirdNichtDoppeltBegonnen() async {
        let modell = await eingerichtet(hier: 10, schuebe: [mails(11...20)])
        #expect(modell.listenende == .laedt)
        await attrappe.aendern { $0.nachholenAnhalten = true }
        let holt = Task { await modell.mehr() }
        while await !attrappe.haeltNachholen { await Task.yield() }
        #expect(modell.listenende == .laedt)
        await modell.mehr()
        await modell.aeltereHolen()
        #expect(await nachgeholt() == 1)
        await attrappe.weiterholen()
        await holt.value
        #expect(kennungen(modell) == nummern(1...20))
        #expect(modell.listenende == .alles)
    }

    @Test func offlineWartetBisDerServerWiederDaIst() async {
        let modell = await eingerichtet(hier: 10, schuebe: [mails(11...20)])
        await attrappe.aendern { $0.fehler["aeltereNachholen"] = .NichtErreichbar(grund: "kein Netz") }
        await modell.mehr()
        #expect(modell.listenende == .offline)
        #expect(modell.meldung == nil, "Ruhig, keine Leiste")
        await modell.mehr()
        #expect(await nachgeholt() == 1, "Nicht von allein noch einmal")

        await attrappe.aendern { $0.fehler = [:] }
        await modell.verarbeiten(.abgleichFertig(kontoId: "k", ordnerId: "k/Sent", neue: 0, geaendert: false))
        #expect(modell.listenende == .offline, "Ein anderer Ordner sagt nichts")
        await modell.verarbeiten(.abgleichFertig(kontoId: "k", ordnerId: "k/INBOX", neue: 0, geaendert: false))
        #expect(modell.listenende == .laedt)
        await modell.mehr()
        #expect(kennungen(modell) == nummern(1...20))
    }

    @Test func einFehlerBleibtStehenBisJemandEsErneutVersucht() async {
        let modell = await eingerichtet(hier: 10, schuebe: [mails(11...20)])
        await attrappe.aendern { $0.fehler["aeltereNachholen"] = .Unerwartet(grund: "NO") }
        await modell.mehr()
        #expect(modell.listenende == .fehler("Der Server antwortet unerwartet: NO"))
        #expect(modell.meldung == nil)
        await modell.mehr()
        #expect(await nachgeholt() == 1)
        await attrappe.aendern { $0.fehler = [:] }
        await modell.aeltereHolen()
        #expect(kennungen(modell) == nummern(1...20))
    }

    /// Alles Nachgeholte gehörte zu Gesprächen, die schon dastehen.
    @Test func ohneNeueZeileGehtEsErstAufKnopfdruckWeiter() async {
        let modell = await eingerichtet(hier: 10, schuebe: [[], mails(11...20)])
        await modell.mehr()
        await modell.mehr()
        #expect(await nachgeholt() == 1)
        #expect(modell.listenende == .knopf)
        await modell.aeltereHolen()
        #expect(kennungen(modell) == nummern(1...20))
    }

    @Test func gefiltertOderAndersSortiertHoltNurDerKnopf() async {
        let modell = await eingerichtet(hier: 10, schuebe: [mails(11...20)])
        #expect(modell.nachholhinweis == nil)
        await modell.filtern(.ungelesen)
        await modell.mehr()
        #expect(modell.nachholhinweis == .knopf)
        await modell.filtern(.alle)
        await modell.sortieren(.aeltesteZuerst)
        await modell.mehr()
        #expect(await nachgeholt() == 0)
        #expect(modell.listenende == nil)
        #expect(modell.nachholhinweis == .knopf)
        await attrappe.aendern { $0.fehler["aeltereNachholen"] = .NichtErreichbar(grund: "kein Netz") }
        await modell.aeltereHolen()
        #expect(modell.nachholhinweis == .offline)
        await attrappe.aendern { $0.fehler = [:] }
        await modell.aeltereHolen()
        #expect(kennungen(modell) == nummern(1...20).reversed())
        #expect(modell.nachholhinweis == nil, "Der Ordner ist vollständig")
    }

    /// Noch steht die alte, kurze Liste da; ihr Ende sagt nichts über die neue.
    @Test func zwischenWahlUndNeuerListeWirdNichtGeholt() async {
        let modell = await eingerichtet(hier: 10, schuebe: [mails(11...20)])
        await modell.filtern(.ungelesen)
        await attrappe.aendern { $0.listeAnhalten = true }
        let liest = Task { await modell.filtern(.alle) }
        while await !attrappe.haelt { await Task.yield() }
        #expect(modell.listenende == nil)
        await modell.mehr()
        #expect(await nachgeholt() == 0)
        await attrappe.weiterlesen()
        await liest.value
        #expect(modell.listenende == .laedt)
    }

    /// Anders gewählt, während geholt wird: Die neue Liste zeigt das Geholte auch.
    @Test func eineWahlWaehrendDesNachholensVerliertNichts() async {
        let modell = await eingerichtet(hier: 10, schuebe: [mails(11...20)])
        await attrappe.aendern { $0.nachholenAnhalten = true }
        let holt = Task { await modell.mehr() }
        while await !attrappe.haeltNachholen { await Task.yield() }
        await modell.sortieren(.aeltesteZuerst)
        #expect(kennungen(modell) == nummern(1...10).reversed())
        await attrappe.weiterholen()
        await holt.value
        #expect(kennungen(modell) == nummern(1...20).reversed())
        #expect(modell.nachschub == .bereit)
    }

    @Test func eineHaengendeSeiteSperrtDieNaechsteListeNicht() async {
        let modell = await eingerichtet(hier: 200, schuebe: [])
        await attrappe.aendern { $0.listeAnhalten = true }
        let haengt = Task { await modell.mehr() }
        while await !attrappe.haelt { await Task.yield() }
        await modell.ordnerWaehlen("k/Sent")
        await modell.mehr()
        #expect(modell.zeilen.count == 100)
        await attrappe.weiterlesen()
        await haengt.value
        #expect(modell.zeilen.count == 100, "Die alte Seite gehört nicht hierher")
    }

    /// Der Abgleich verschiebt die Marke; die Seite ab der alten wird verworfen.
    @Test func eineSeiteAbAlterMarkeSperrtDieNeueNicht() async {
        let modell = await eingerichtet(hier: 200, schuebe: [])
        await attrappe.aendern { $0.listeAnhalten = true }
        let haengt = Task { await modell.mehr() }
        while await !attrappe.haelt { await Task.yield() }
        await attrappe.aendern { $0.markenart = "b" }
        await modell.verarbeiten(.abgleichFertig(kontoId: "k", ordnerId: "k/INBOX", neue: 1, geaendert: true))
        #expect(modell.weitereMarke == "50b")
        await modell.mehr()
        #expect(kennungen(modell) == nummern(1...100))
        await attrappe.weiterlesen()
        await haengt.value
        #expect(kennungen(modell) == nummern(1...100))
        #expect(modell.weitereMarke == "100b")
    }

    /// Auch nicht, wenn während des Neulesens weitergeblättert wurde.
    @Test func einAbgleichBlaettertNichtZurueck() async {
        let modell = await eingerichtet(hier: 200, schuebe: [])
        await modell.mehr()
        await attrappe.aendern { $0.listeAnhalten = true }
        let liest = Task {
            await modell.verarbeiten(.abgleichFertig(kontoId: "k", ordnerId: "k/INBOX", neue: 1, geaendert: true))
        }
        while await !attrappe.haelt { await Task.yield() }
        await modell.mehr()
        #expect(modell.zeilen.count == 150)
        await attrappe.weiterlesen()
        await liest.value
        #expect(kennungen(modell) == nummern(1...150))
    }

    /// Ein kurzer, vollständiger Ordner und die Entwürfe haben unten nichts zu sagen.
    @Test func ohneBlaetternBleibtDasEndeStill() async {
        let modell = await eingerichtet(hier: 10, schuebe: [])
        #expect(modell.listenende == nil)
        await attrappe.aendern { $0.schuebe = [[]] }
        await modell.ordnerWaehlen("k/Drafts")
        await modell.mehr()
        await modell.aeltereHolen()
        #expect(modell.listenende == nil)
        #expect(await nachgeholt() == 0)
    }
}
