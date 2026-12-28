import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@Suite("Blatthöhe")
struct BlatthoeheTests {
    private func fertigesBlatt(_ hoehe: CGFloat) -> Blatthoehe {
        var blatt = Blatthoehe()
        _ = blatt.gemessen(hoehe)
        blatt.fertig()
        return blatt
    }

    @Test func waechstMitDerMailUndSchrumpftNicht() {
        var blatt = Blatthoehe()
        // `#expect` erlaubt keine verändernden Aufrufe, deshalb vorab.
        let geaendert = [300.2, 200, 900].map { blatt.gemessen($0) }
        #expect(geaendert == [true, false, true])
        #expect(blatt.hoehe == 900)
    }

    @Test func rundetAuf() {
        #expect(fertigesBlatt(300.2).hoehe == 301)
    }

    /// `100vh` und darunter noch 50: Jeder Schritt macht die nächste Meldung grösser.
    @Test func werSichNachDemFensterRichtetLaeuftNichtWeg() {
        var blatt = fertigesBlatt(500)
        for _ in 0..<20 { _ = blatt.gemessen(blatt.hoehe + 50) }
        #expect(blatt.hoehe == 500)
    }

    /// Gegenprobe: Verschieden hohe Nachzügler sind kein Weglaufen.
    @Test func ungleicheSchritteZaehlenAlle() {
        var blatt = fertigesBlatt(500)
        for hoehe in [550, 600, 700, 720] as [CGFloat] { _ = blatt.gemessen(hoehe) }
        #expect(blatt.hoehe == 720)
    }
}

@MainActor
@Suite("Mailbilder")
struct MailbilderTests {
    let attrappe = Attrappe()

    /// Ein fremdes Bild zu holen ist eine Lesebestätigung: nur nach Zustimmung,
    /// und die gilt für diese eine Nachricht.
    @Test func fremdesNurNachZustimmungJeNachricht() async {
        let bilder = Mailbilder(quelle: FesteQuelle(attrappe: attrappe))
        bilder.erlauben("n1")
        _ = await bilder.holen("n2", .fremd(adresse: "https://x.example/a.png"))
        #expect(await attrappe.aufrufe.isEmpty)
        _ = await bilder.holen("n1", .fremd(adresse: "https://x.example/a.png"))
        #expect(await attrappe.aufrufe == ["fremdesBild"])
    }

    @Test func eingebetteteBilderOhneZustimmung() async {
        let bilder = Mailbilder(quelle: FesteQuelle(attrappe: attrappe))
        #expect(await bilder.holen("n1", .inline(contentId: "logo@x"))?.content == Data([1, 2, 3]))
        #expect(await bilder.holen("n1", .abgelehnt) == nil)
        await attrappe.aendern { $0.fehler["inlineBild:weg"] = .NotFound(what: "weg") }
        #expect(await bilder.holen("n1", .inline(contentId: "weg")) == nil)
    }
}

@Suite("Stapel")
struct StapelTests {
    private func mail(
        _ id: String, am: Int64 = 0, ungelesen: Bool = false, vonMir: Bool = false, antwortAuf: String? = nil,
        faltung: QuoteFold? = nil, koerper: Body = .text(content: "Hallo")
    ) -> MessageInfo {
        var eine = nachricht(id, ungelesen: ungelesen, koerper: koerper)
        eine.sentAt = am
        eine.fromMe = vonMir
        eine.replyToId = antwortAuf
        eine.quoteFold = faltung
        return eine
    }

    @Test func offenSindDieNeuesteUndAlleUngelesenen() {
        #expect(Stapel.anfangs([mail("1"), mail("2", ungelesen: true), mail("3"), mail("4")]).offen == ["2", "4"])
        #expect(Stapel.anfangs([]).offen.isEmpty)
    }

    /// Die erste und die letzten beiden vor dem Offenen bleiben stehen.
    @Test(arguments: [
        ([false, false, false, false, true], nil),
        ([false, false, false, false, false, true], 1..<3),
        ([false, false, false, false, false, false, false, true], 1..<5),
        ([true, false, false, true, false, false, false, false, true], 4..<6),
        ([false, false, false, false, false, false], 1..<4),
        ([], nil),
    ] as [([Bool], Range<Int>?)])
    func buendelErstAbVier(offen: [Bool], erwartet: Range<Int>?) {
        #expect(buendel(offen) == erwartet)
    }

    @Test func dasBuendelStehtAnSeinerStelleUndGehtAuf() {
        let alle = (1...7).map { mail("\($0)") }
        var stapel = Stapel.anfangs(alle)
        #expect(eintraege(alle, stapel).map(\.id) == ["1", "buendel", "5", "6", "7"])
        stapel.buendelOffen = true
        #expect(eintraege(alle, stapel).map(\.id) == ["1", "2", "3", "4", "5", "6", "7"])
    }

    @Test func bezugNurWennErNichtDarueberSteht() {
        let alle = [mail("1"), mail("2", vonMir: true, antwortAuf: "1"), mail("3", antwortAuf: "1"), mail("4", antwortAuf: "2"), mail("5", antwortAuf: "weg")]
        #expect(alle.indices.map { bezug(alle, $0) } == [nil, nil, "auf Anna", "auf deine Nachricht", nil])
    }

    @Test func antwortenMeintDieLetzteOffene() {
        let alle = [mail("1"), mail("2"), mail("3")]
        #expect(antwortziel(alle, Stapel(offen: ["1", "2"]))?.id == "2")
        #expect(antwortziel(alle, Stapel())?.id == "3")
    }

    @Test func vorschauOhneZitate() {
        #expect(vorschau(.text(content: "Guten Tag,\r\n\r\n> alt\n  passt so.")) == "Guten Tag, passt so.")
        #expect(vorschau(.text(content: String(repeating: "a", count: 300))).count == 160)
    }

    /// Die eigene Antwort kommt später als ihre Nachfolgerin und rückt an ihre Stelle.
    @Test func nachgezogenBehaeltDenKoerperUndSortiert() {
        let bisher = [mail("1", am: 1, koerper: .text(content: "steht")), mail("3", am: 3)]
        let frisch = [mail("1", am: 1, ungelesen: true, koerper: .text(content: "neu")), mail("3", am: 3, antwortAuf: "2"), mail("2", am: 2, vonMir: true)]
        let neu = nachgezogen(bisher, frisch)
        #expect(neu.map(\.id) == ["1", "2", "3"])
        #expect(vorschau(neu[0].body) == "steht")
        #expect(neu[0].unread)
        #expect(neu[2].replyToId == "2")
    }

    @Test func anderswoArchiviertBleibtStehen() {
        #expect(nachgezogen([mail("1")], []).map(\.id) == ["1"])
        #expect(nachgezogen([mail("1")], [mail("9")]).map(\.id) == ["1"])
    }

    @Test func sichtbarIstDieGefalteteFassung() async {
        let faltung = QuoteFold(withoutQuote: "ohne Verlauf", quotedCount: 2, withoutSignature: "ohne Signatur", signatureLine: "Anna")
        let eine = mail("1", faltung: faltung, koerper: .text(content: "alles"))
        let gekuerzt = await fassungen([eine, mail("2")])
        #expect(Set(gekuerzt.keys) == ["1"])
        func text(_ stapel: Stapel) -> String { vorschau(sichtbar(eine, gekuerzt["1"], stapel)) }
        #expect(text(Stapel()) == "ohne Signatur")
        #expect(text(Stapel(signaturOffen: ["1"])) == "ohne Verlauf")
        #expect(text(Stapel(verlaufOffen: ["1"])) == "alles")
        #expect(vorschau(sichtbar(mail("2"), nil, Stapel())) == "Hallo")
    }

    /// Auch das Original zeigt die gekürzte Mail, also muss ihr HTML mit.
    @Test func gefaltetesHtmlWirdNeuZerlegt() async throws {
        let html = "<p>Neu</p>"
        let eine = mail(
            "1", faltung: QuoteFold(withoutQuote: html, quotedCount: 1, withoutSignature: nil, signatureLine: nil),
            koerper: .html(document: documentFromHtml(html: "<p>Neu</p><blockquote>Alt</blockquote>"), textFallback: "Neu", html: "<p>Neu</p><blockquote>Alt</blockquote>")
        )
        let kurz = try #require(await fassungen([eine])["1"]?.ohneVerlauf)
        guard case let .html(_, _, zeigt) = kurz else {
            Issue.record("kein HTML")
            return
        }
        #expect(zeigt == html)
    }

    @Test func derHinweisNenntDieZahl() {
        #expect(historyText(1, hidden: true) == "1 zitierte Nachricht ausgeblendet, sie steht im Gespräch")
        #expect(historyText(3, hidden: true) == "3 zitierte Nachrichten ausgeblendet, alle stehen im Gespräch")
        #expect(historyText(3, hidden: false) == "Verlauf eingeblendet")
    }
}

private func strom(_ ereignisse: [Event]) -> AsyncStream<Event> {
    AsyncStream { fluss in
        for ereignis in ereignisse { fluss.yield(ereignis) }
        fluss.finish()
    }
}

private func abgleich(_ konto: String, _ ordner: String, geaendert: Bool = false) -> Event {
    .syncFinished(accountId: konto, folderId: ordner, newOnes: 0, changed: geaendert)
}

@MainActor
@Suite("Gesendet abrufen")
struct GesendetabrufTests {
    let attrappe = Attrappe()

    @Test func einmalJeKonto() async {
        let abruf = Gesendetabruf(quelle: FesteQuelle(attrappe: attrappe))
        await abruf.hoeren(strom([abgleich("a", "a/INBOX"), abgleich("a", "a/INBOX"), abgleich("b", "b/INBOX")]))
        #expect(await attrappe.aufrufe == ["gesendetAbgleichen:a", "gesendetAbgleichen:b"])
    }

    /// Beim ersten Abgleich kennt der Kern den Ordner oft noch nicht.
    @Test func unbekannterOrdnerWirdNochEinmalVersucht() async {
        await attrappe.aendern { $0.gesendetBekannt = false }
        let abruf = Gesendetabruf(quelle: FesteQuelle(attrappe: attrappe))
        await abruf.hoeren(strom([abgleich("a", "a/INBOX"), abgleich("a", "a/INBOX")]))
        #expect(await attrappe.aufrufe.count == 2)
    }
}

@MainActor
@Suite("Offenes Gespräch")
struct OffenesGespraechTests {
    let attrappe = Attrappe()

    private func offenes(_ nachrichten: [MessageInfo]) async -> GespraechModell {
        await attrappe.aendern { $0.nachrichtenJeGespraech["t"] = nachrichten }
        let modell = GespraechModell(quelle: FesteQuelle(attrappe: attrappe), ordnerId: "k/INBOX", threadId: "t")
        await modell.laden()
        return modell
    }

    private func ladungen() async -> Int {
        await attrappe.aufrufe.count { $0 == "gespraech" }
    }

    @Test func eigeneAntwortKommtZugeklapptDazu() async {
        let modell = await offenes([nachricht("n1")])
        await attrappe.aendern { $0.nachrichtenJeGespraech["t"] = [nachricht("n1"), nachricht("n2")] }
        await modell.hoeren(strom([abgleich(modell.kontoId, "k/Sent")]))
        #expect(modell.nachrichten.map(\.id) == ["n1", "n2"])
        #expect(modell.stapel.offen == ["n1"])
    }

    /// Der Beobachter meldet sich im Takt: Nachgelesen wird nur, wenn es etwas gibt.
    @Test func nachgezogenNurBeimErstenMalOderBeiAenderung() async {
        let modell = await offenes([nachricht("n1")])
        let vorher = await ladungen()
        let konto = modell.kontoId
        await modell.hoeren(strom([
            abgleich("fremd", "fremd/INBOX", geaendert: true),
            abgleich(konto, "k/Sent"), abgleich(konto, "k/Sent"), abgleich(konto, "k/Sent", geaendert: true),
        ]))
        #expect(await ladungen() - vorher == 2)
    }

    /// Eine nachgezogene ungelesene Nachricht gilt erst als gelesen, wenn sie aufgeht.
    @Test func aufklappenSetztGelesen() async {
        let modell = await offenes([nachricht("n1")])
        await attrappe.aendern { $0.nachrichtenJeGespraech["t"] = [nachricht("n1"), nachricht("n2", ungelesen: true)] }
        await modell.hoeren(strom([abgleich(modell.kontoId, "k/INBOX")]))
        #expect(await !attrappe.aufrufe.contains { $0.hasPrefix("nachrichtenGelesenSetzen") })
        await modell.umklappen { $0.offen.umschalten("n2") }
        #expect(await attrappe.aufrufe.last == "nachrichtenGelesenSetzen:n2:true")
        #expect(modell.nachrichten.allSatisfy { !$0.unread })
    }
}

/// Approved senders (#11657): the core decides per message, the app follows.
@MainActor
@Suite("Image approvals")
struct ImageApprovalTests {
    let attrappe = Attrappe()

    @Test func anApprovedAndConfirmedSenderLoadsAtOnce() async {
        await attrappe.aendern {
            $0.imageStates["n1"] = RemoteContentState(localId: "n1", sender: "shop@x.example", permission: .allowed)
            $0.imageStates["n2"] = RemoteContentState(localId: "n2", sender: "fake@x.example", permission: .unverified)
        }
        let bilder = Mailbilder(quelle: FesteQuelle(attrappe: attrappe))
        await bilder.refresh(["n1", "n2", "n3"])
        #expect(bilder.allowed("n1"))
        // Not confirmed by the mail server: blocked, though the address is approved.
        #expect(!bilder.allowed("n2"))
        #expect(!bilder.allowed("n3"))
        _ = await bilder.holen("n2", .fremd(adresse: "https://x.example/a.png"))
        #expect(await !attrappe.aufrufe.contains("fremdesBild"))
    }

    @Test func approvingAsksTheCoreAgain() async throws {
        await attrappe.aendern {
            $0.imageStates["n1"] = RemoteContentState(localId: "n1", sender: "shop@x.example", permission: .notAllowed)
        }
        let bilder = Mailbilder(quelle: FesteQuelle(attrappe: attrappe))
        await bilder.refresh(["n1"])
        #expect(!bilder.allowed("n1"))
        await attrappe.aendern {
            $0.imageStates["n1"] = RemoteContentState(localId: "n1", sender: "shop@x.example", permission: .allowed)
        }
        try await bilder.approve("shop@x.example")
        #expect(await attrappe.imageApprovals == ["shop@x.example"])
        #expect(bilder.allowed("n1"))
    }

    /// Revoking keeps what is open loaded; only the next mail asks again.
    @Test func revokingKeepsTheOpenMail() async throws {
        await attrappe.aendern {
            $0.imageApprovals = ["shop@x.example"]
            $0.imageStates["n1"] = RemoteContentState(localId: "n1", sender: "shop@x.example", permission: .allowed)
        }
        let bilder = Mailbilder(quelle: FesteQuelle(attrappe: attrappe))
        await bilder.refresh(["n1"])
        await attrappe.aendern {
            $0.imageStates["n1"] = RemoteContentState(localId: "n1", sender: "shop@x.example", permission: .notAllowed)
        }
        try await bilder.revoke("shop@x.example")
        #expect(await attrappe.imageApprovals.isEmpty)
        #expect(bilder.allowed("n1"))
        #expect(bilder.states["n1"]?.permission == .notAllowed)
    }
}

/// What the button in the header offers, and when it says that something is hidden (#12048).
@MainActor
@Suite("View panel")
struct ViewPanelTests {
    private let bilder = Mailbilder(quelle: FesteQuelle(attrappe: Attrappe()))

    private func folded(signature: Bool, quote: Bool) -> MessageInfo {
        var one = nachricht("n1")
        one.quoteFold = QuoteFold(
            withoutQuote: quote ? "a" : nil, quotedCount: quote ? 2 : 0,
            withoutSignature: signature ? "b" : nil, signatureLine: signature ? "Lena Sommer" : nil
        )
        return one
    }

    @Test func aPlainTextMailOffersNothing() {
        #expect(!ViewOptions(message: nachricht("n1"), stack: Stapel(), images: nil, plain: nil).any)
        #expect(ViewOptions(message: nachricht("n1"), stack: Stapel(), images: nil, plain: false).any)
    }

    @Test func whatIsHiddenColoursTheButton() {
        let mail = folded(signature: true, quote: true)
        #expect(ViewOptions(message: mail, stack: Stapel(), images: nil, plain: false).shortened)
        // With the history open the mail is whole; the signature has no row then.
        let open = ViewOptions(message: mail, stack: Stapel(verlaufOffen: ["n1"]), images: nil, plain: false)
        #expect(!open.shortened)
        #expect(open.signatureLine == nil)
        #expect(open.history)
        let whole = ViewOptions(message: folded(signature: true, quote: false), stack: Stapel(signaturOffen: ["n1"]), images: nil, plain: false)
        #expect(!whole.shortened)
        #expect(whole.signatureLine == "Lena Sommer")
    }

    @Test func imagesHaveARowUntilTheyAreLoadedByATap() {
        let mail = nachricht("n1")
        let blocked = ViewOptions(message: mail, stack: Stapel(), images: RemoteImages("n1", bilder), plain: false)
        #expect(blocked.imageRow)
        #expect(blocked.shortened)
        bilder.erlauben("n1")
        let loaded = ViewOptions(message: mail, stack: Stapel(), images: RemoteImages("n1", bilder), plain: false)
        #expect(!loaded.imageRow)
        #expect(!loaded.shortened)
    }
}
