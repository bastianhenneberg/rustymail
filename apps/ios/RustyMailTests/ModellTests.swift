import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@MainActor
@Suite("Postfach")
struct PostfachModellTests {
    let attrappe = Attrappe()

    private func eingerichtet() async -> PostfachModell {
        await attrappe.aendern {
            $0.kontenListe = [konto("k")]
            $0.ordnerJeKonto["k"] = [ordner("k/Archiv", .archive, "Archiv"), ordner("k/INBOX", .inbox, "INBOX")]
            $0.zeilenJeOrdner["k/INBOX"] = [zeile("1"), zeile("2")]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.label })
        await modell.laden()
        return modell
    }

    @Test func zeigtDenPosteingangZuerst() async {
        let modell = await eingerichtet()
        #expect(modell.kontoId == "k")
        #expect(modell.ordnerId == "k/INBOX")
        #expect(modell.ordner.map(\.role) == [.inbox, .archive])
        #expect(modell.zeilen.map(\.threadId) == ["1", "2"])
    }

    /// Geschrieben auf einem anderen Gerät: da, sobald der Ordner offen ist (#1932).
    @Test func entwuerfeVonAnderenGeraetenKommenBeimOeffnen() async {
        let modell = await eingerichtet()
        await attrappe.aendern {
            $0.ordnerJeKonto["k"]?.append(ordner("k/Drafts", .drafts, "Drafts"))
            $0.beimServer["k/Drafts"] = [zeile("fern")]
        }
        await modell.kontoWaehlen("k")
        await modell.ordnerWaehlen("k/Drafts")
        #expect(modell.zeilen.map(\.threadId) == ["fern"])
        // Erst die eigenen hin, sonst käme eine überholte Fassung zurück.
        #expect(await attrappe.aufrufe.filter { $0.contains("bgleichen") }.suffix(2) == ["entwuerfeAbgleichen", "abgleichen:k/Drafts"])
    }

    /// "Jetzt abgleichen" at the account (#11907): new mail is in the open list.
    @Test func anAccountSyncBringsNewMailAndRunsOnce() async {
        let modell = await eingerichtet()
        await attrappe.aendern {
            $0.beimServer["k/INBOX"] = [zeile("3")]
            $0.syncHolds = true
        }
        let first = Task { await modell.syncAccount("k") }
        while await !attrappe.holdsSync { await Task.yield() }
        #expect(modell.syncingAccounts == ["k"])
        await modell.syncAccount("k")
        await attrappe.releaseSync()
        await first.value
        #expect(modell.syncingAccounts.isEmpty)
        #expect(await attrappe.aufrufe.filter { $0 == "syncAccount:k" }.count == 1)
        #expect(modell.zeilen.map(\.threadId).contains("3"))
        #expect(modell.syncFailures.isEmpty)
    }

    /// #12026: archiving creates "Archiv / 2024"; the list has it without a sync.
    @Test func aNewFolderAppearsByItself() async {
        let modell = await eingerichtet()
        await attrappe.aendern { $0.ordnerJeKonto["k"]?.append(ordner("k/Archiv/2024", .other, "2024")) }
        await modell.verarbeiten(.foldersChanged(accountId: "other"))
        #expect(modell.ordner.count == 2)
        await modell.verarbeiten(.foldersChanged(accountId: "k"))
        #expect(modell.ordner.map(\.label).contains("2024"))
        #expect(modell.ordnerId == "k/INBOX")
        #expect(modell.zeilen.map(\.threadId) == ["1", "2"])
    }

    @Test func aFailedAccountSyncStaysAtTheAccountUntilOneWorks() async {
        let modell = await eingerichtet()
        await attrappe.aendern { $0.fehler["syncAccount:k"] = .Unreachable(reason: "offline") }
        await modell.syncAccount("k")
        #expect(modell.syncFailures["k"]?.contains("offline") == true)
        #expect(modell.syncingAccounts.isEmpty)
        #expect(modell.meldung == nil)
        await modell.verarbeiten(.syncFinished(accountId: "k", folderId: "k/INBOX", newOnes: 0, changed: false))
        #expect(modell.syncFailures.isEmpty)
    }

    @Test func mehrHaengtOhneDoppelteAn() async {
        await attrappe.aendern {
            $0.weitereMarke = "m"
            $0.folgeseite = [zeile("2"), zeile("3")]
        }
        let modell = await eingerichtet()
        await modell.mehr()
        #expect(modell.zeilen.map(\.threadId) == ["1", "2", "3"])
        #expect(modell.weitereMarke == nil)
    }

    @Test func archivierenNimmtSofortRausUndQuittiert() async {
        var quittungen: [Quittung] = []
        await attrappe.aendern {
            $0.kontenListe = [konto("k")]
            $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .inbox, "INBOX")]
            $0.zeilenJeOrdner["k/INBOX"] = [zeile("1"), zeile("2")]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), melden: { quittungen.append($0) })
        await modell.laden()
        await modell.wegraeumen(["1"], nach: .archiv)
        #expect(modell.zeilen.map(\.threadId) == ["2"])
        #expect(quittungen.first?.text == "1 Gespräch archiviert")
        #expect(quittungen.first?.verschiebung != nil)
        #expect(await attrappe.aufrufe.contains("wegraeumen:archive"))
    }

    @Test func fehlerBringtDieZeileZurueck() async {
        await attrappe.aendern { $0.fehler["wegraeumen:trash"] = .Unreachable(reason: "offline") }
        let modell = await eingerichtet()
        await modell.wegraeumen(["1"], nach: .papierkorb)
        #expect(modell.zeilen.map(\.threadId).contains("1"))
        #expect(modell.meldung?.contains("offline") == true)
    }

    @Test func ereignisseAendernDieListe() async {
        let modell = await eingerichtet()
        await modell.verarbeiten(.rowsChanged(folderId: "k/INBOX", rows: [zeile("3", am: 5_000), zeile("1", betreff: "Neu")]))
        #expect(modell.zeilen.first { $0.threadId == "1" }?.subject == "Neu")
        #expect(modell.zeilen.first?.threadId == "3")
        await modell.verarbeiten(.rowsGone(folderId: "k/INBOX", threadIds: ["2"]))
        #expect(!modell.zeilen.contains { $0.threadId == "2" })
        // Ein anderer Ordner geht diese Liste nichts an.
        await modell.verarbeiten(.rowsGone(folderId: "k/Archiv", threadIds: ["1"]))
        #expect(modell.zeilen.contains { $0.threadId == "1" })
    }

    /// Namen und Kreise stehen oft erst in der geholten Mail (#11648).
    @Test(arguments: [(UInt32(3), 1), (UInt32(0), 0)])
    func nachDemVorladenLiestDieListeNeu(geholt: UInt32, zusaetzlich: Int) async {
        await attrappe.aendern { $0.vorgeladen = geholt }
        let modell = await eingerichtet()
        await modell.vorladenAbwarten()
        // Einmal beim Wählen, einmal nach dem Abgleich.
        #expect(await attrappe.aufrufe.count { $0 == "gespraechsliste" } == 2 + zusaetzlich)
    }

    @Test func ordnerSortiert() {
        let liste = sortiert([ordner("a", .trash, "Papierkorb"), ordner("b", .other, "B"), ordner("c", .inbox, "INBOX"), ordner("d", .other, "A")])
        #expect(liste.map(\.id) == ["c", "a", "d", "b"])
    }
}

@MainActor
@Suite("Gespräch")
struct GespraechModellTests {
    let attrappe = Attrappe()

    @Test func ungelesenesWirdGelesen() async {
        await attrappe.aendern { $0.nachrichtenJeGespraech["t"] = [nachricht("n1", ungelesen: true)] }
        let modell = GespraechModell(quelle: FesteQuelle(attrappe: attrappe), ordnerId: "k/INBOX", threadId: "t")
        await modell.laden()
        #expect(modell.nachrichten.count == 1)
        #expect(!modell.laedt)
        #expect(await attrappe.aufrufe.contains("gelesenSetzen:true"))
    }

    /// The menu takes “Als Spam” from these folders: not for a mail that is spam already (#12070).
    @Test func theSpamFolderIsNoTargetForItsOwnMail() async {
        await attrappe.aendern {
            $0.nachrichtenJeGespraech["t"] = [nachricht("n1")]
            $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .inbox, "INBOX"), ordner("k/Junk", .spam, "Junk")]
        }
        for (folder, spam) in [("k/INBOX", "k/Junk"), ("k/Junk", nil)] {
            let modell = GespraechModell(quelle: FesteQuelle(attrappe: attrappe), ordnerId: folder, threadId: "t")
            await modell.laden()
            #expect(!modell.ordner.isEmpty)
            #expect(folderForRole(folders: modell.ordner, role: .spam)?.id == spam)
        }
    }

    @Test func gelesenesBleibtUnberuehrt() async {
        await attrappe.aendern { $0.nachrichtenJeGespraech["t"] = [nachricht("n1")] }
        let modell = GespraechModell(quelle: FesteQuelle(attrappe: attrappe), ordnerId: "k/INBOX", threadId: "t")
        await modell.laden()
        #expect(await !attrappe.aufrufe.contains { $0.hasPrefix("gelesenSetzen") })
    }

    @Test func archivierenSchliesst() async {
        var quittung: Quittung?
        let modell = GespraechModell(quelle: FesteQuelle(attrappe: attrappe), ordnerId: "k/INBOX", threadId: "t", melden: { quittung = $0 })
        await modell.archivieren()
        #expect(modell.weg)
        #expect(quittung?.text == "1 Gespräch archiviert")
        #expect(modell.kontoId == "k")
    }

    @Test func markierenSchaltetUm() async {
        let modell = GespraechModell(quelle: FesteQuelle(attrappe: attrappe), ordnerId: "k/INBOX", threadId: "t")
        await modell.markieren()
        #expect(modell.markiert)
        #expect(await attrappe.aufrufe == ["markieren:true"])
    }
}

@MainActor
@Suite("Schreiben")
struct SchreibenModellTests {
    let attrappe = Attrappe()

    private func antwort() async -> SchreibenModell {
        await attrappe.aendern {
            $0.vorlage = ComposeTemplate(
                accountId: "k", kind: .reply, draftId: "e1", signature: "-- \nAnna", htmlSignature: false, formatted: false, referenceLocalId: "n1",
                to: [Address(name: "Bob", address: "b@x.example")], cc: [], subject: "Re: Hallo",
                quote: Quote(from: Address(name: "Bob", address: "b@x.example"), to: [], cc: [], subject: "Hallo", sentAt: 0, text: "> alt", document: ComposeDocument(blocks: [])),
                attachments: []
            )
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .vorlage(kontoId: "k", art: .reply, bezugNachrichtId: "n1"), pause: .milliseconds(10))
        await modell.laden()
        return modell
    }

    @Test func vorlageFuelltDieMaske() async {
        let modell = await antwort()
        #expect(modell.inhalt?.to == "Bob <b@x.example>")
        #expect(modell.inhalt?.subject == "Re: Hallo")
        #expect(modell.inhalt?.text.hasPrefix("\n\n-- \nAnna\n\nAm ") == true)
        #expect(modell.inhalt?.text.hasSuffix("> alt") == true)
    }

    /// Mit HTML-Signatur legt der Kern keinen Signaturtext vor; sie geht
    /// über `mitSignatur` mit (#11448).
    @Test func htmlSignaturGehtUeberDasFeldMit() async {
        await attrappe.aendern {
            $0.vorlage = ComposeTemplate(accountId: "k", kind: .new, draftId: "e1", signature: nil, htmlSignature: true, formatted: false, referenceLocalId: nil,
                                        to: [], cc: [], subject: "", quote: nil, attachments: [])
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .vorlage(kontoId: "k", art: .new, bezugNachrichtId: nil))
        await modell.laden()
        #expect(modell.inhalt?.withSignature == true)
        #expect(modell.inhalt?.text == "")
        let ohne = await antwort()
        #expect(ohne.inhalt?.withSignature == false)
    }

    /// Eine neue Mail mit nichts als der Signatur ist kein Entwurf. Eine
    /// unberührte Antwort schon — ihr An-Feld ist Inhalt, wie unter Android.
    @Test func unberuehrteNeueMailWirdNichtGesichert() async {
        await attrappe.aendern {
            $0.vorlage = ComposeTemplate(accountId: "k", kind: .new, draftId: "e1", signature: "-- \nAnna", htmlSignature: false, formatted: false, referenceLocalId: nil,
                                        to: [], cc: [], subject: "", quote: nil, attachments: [])
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .vorlage(kontoId: "k", art: .new, bezugNachrichtId: nil))
        await modell.laden()
        await modell.sichernOderMelden()
        #expect(await attrappe.gespeichert.isEmpty)
        let antwort = await antwort()
        await antwort.sichernOderMelden()
        #expect(await attrappe.gespeichert.count == 1)
    }

    @Test func tippenSichertNachDerPause() async {
        let modell = await antwort()
        modell.aendern { $0.text = "Danke!" + $0.text }
        modell.aendern { $0.text = "Danke, Bob!" + $0.text.dropFirst(6) }
        try? await Task.sleep(for: .milliseconds(150))
        await bisRuhig()
        let gespeichert = await attrappe.gespeichert
        #expect(gespeichert.count == 1)
        #expect(gespeichert.first?.stand == 1)
        #expect(gespeichert.first?.inhalt.text.hasPrefix("Danke, Bob!") == true)
    }

    @Test func leereNachrichtGehtNichtRaus() async {
        await attrappe.aendern {
            $0.vorlage = ComposeTemplate(accountId: "k", kind: .new, draftId: "e1", signature: "-- \nAnna", htmlSignature: false, formatted: false, referenceLocalId: nil,
                                        to: [], cc: [], subject: "", quote: nil, attachments: [])
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .vorlage(kontoId: "k", art: .new, bezugNachrichtId: nil))
        await modell.laden()
        await modell.senden()
        #expect(modell.meldung == "Die Nachricht ist leer.")
        #expect(await !attrappe.aufrufe.contains("entwurfSenden"))
    }

    @Test func sendenSichertErst() async {
        let modell = await antwort()
        modell.aendern { $0.text = "Ja." + $0.text }
        await modell.senden()
        #expect(modell.fertig)
        #expect(modell.ergebnis == "Gesendet.")
        let aufrufe = await attrappe.aufrufe
        #expect(aufrufe.suffix(2) == ["entwurfSpeichern", "entwurfSenden"])
    }

    @Test func versandUnklarFragtNach() async {
        await attrappe.aendern { $0.fehler["entwurfSenden"] = .SendingUnclear(since: 42) }
        let modell = await antwort()
        modell.aendern { $0.text = "Ja." + $0.text }
        await modell.senden()
        #expect(modell.versandUnklarSeit == 42)
        #expect(!modell.fertig)
        await modell.versandKlaeren(gesendet: true)
        #expect(modell.fertig)
        #expect(await attrappe.aufrufe.contains("versandKlaeren:true"))
    }

    @Test func ablehnungLaesstDieMaskeOffen() async {
        await attrappe.aendern { $0.fehler["entwurfSenden"] = .LoginRejected(reason: "535") }
        let modell = await antwort()
        modell.aendern { $0.text = "Ja." + $0.text }
        await modell.senden()
        #expect(!modell.fertig)
        #expect(modell.meldung == "Anmeldung abgelehnt: 535")
    }

    @Test func verwerfenOhneSicherungFragtDenKernNicht() async {
        let modell = await antwort()
        await modell.verwerfen()
        #expect(modell.fertig)
        #expect(await !attrappe.aufrufe.contains("entwurfVerwerfen"))
    }

    @Test func entwurfFortsetzen() async {
        await attrappe.aendern {
            $0.entwurf = Draft(id: "e9", state: 7, content: inhalt(an: "b@x.example", text: "Halb"), attachments: [], images: [],
                                 losesFormatting: false, sendingUnclearSince: nil)
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .entwurf(ordnerId: "k/Entwürfe", schluessel: "s"), pause: .milliseconds(10))
        await modell.laden()
        #expect(modell.fortgesetzt)
        modell.aendern { $0.text = "Ganz" }
        await modell.sichernOderMelden()
        #expect(await attrappe.gespeichert.last?.stand == 8)
    }
}

@MainActor
@Suite("Suche")
struct SucheModellTests {
    let attrappe = Attrappe()

    private func treffer(_ id: String) -> SearchHit {
        SearchHit(folderId: "k/INBOX", folderPath: "INBOX", row: zeile(id), subject: [], snippet: [])
    }

    @Test func tippenSuchtLokal() async {
        let eins = treffer("1")
        await attrappe.aendern { $0.suche = { SearchResult(query: $0, hits: [eins], localOnly: true, notSearchedFolders: []) } }
        let modell = SucheModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k", tipppause: .milliseconds(1))
        modell.eingeben("Rech")
        await modell.abwarten()
        #expect(modell.treffer.count == 1)
        #expect(modell.nurLokal)
        #expect(await !attrappe.aufrufe.contains("suchenAufServer"))
    }

    @Test func nurDieLetzteEingabeZaehlt() async {
        let modell = SucheModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k", tipppause: .milliseconds(30))
        modell.eingeben("R")
        modell.eingeben("Re")
        modell.eingeben("Rec")
        await modell.abwarten()
        #expect(await attrappe.aufrufe == ["suchen"])
        #expect(modell.nichtsGefunden)
    }

    @Test func serversucheAufWunsch() async {
        let zwei = [treffer("1"), treffer("2")]
        await attrappe.aendern {
            $0.serversuche = { SearchResult(query: $0, hits: zwei, localOnly: false, notSearchedFolders: ["k/Spam"]) }
        }
        let modell = SucheModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k", tipppause: .milliseconds(1))
        modell.eingeben("Rechnung")
        await modell.abwarten()
        modell.aufDemServerSuchen()
        await modell.abwarten()
        #expect(modell.treffer.count == 2)
        #expect(!modell.nurLokal)
        #expect(modell.nichtDurchsucht == ["k/Spam"])
        #expect(!modell.suchtAufDemServer)
    }

    @Test func leereEingabeLeert() async {
        let modell = SucheModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k", tipppause: .milliseconds(1))
        modell.eingeben("  ")
        modell.aufDemServerSuchen()
        await modell.abwarten()
        #expect(await attrappe.aufrufe.isEmpty)
        #expect(!modell.nichtsGefunden)
    }
}

@MainActor
@Suite("Konto und App")
struct KontoUndAppTests {
    let attrappe = Attrappe()

    private func einstellungen() throws -> AccountSettings {
        var formular = Kontoformular(adresse: "anna@example.org", passwort: "x", imapHost: "imap.example.org", smtpHost: "smtp.example.org")
        formular.imapPort = "993"
        return AccountSettings(id: "k", label: "Arbeit", address: "anna@example.org", senderName: nil,
                                  protocol: .imap, connection: try entwurf(aus: formular).connection, signature: "-- \nAnna",
                                  area: .business)
    }

    /// Formatiert steht die Signatur im Editor (#11456) und geht als Dokument
    /// zurück — geleert ist sie ein leeres Dokument, das der Kern als „keine“
    /// speichert.
    @Test func kontoSpeichertSignatur() async throws {
        let werte = try einstellungen()
        await attrappe.aendern { $0.einstellungen = werte }
        let modell = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await modell.laden()
        #expect(modell.beschriftung == "Arbeit")
        #expect(modell.signaturEditor.dokument() == composeDocumentFromText(text: "-- \nAnna"))
        modell.signatureKind = .html
        modell.signaturEditor.laden(ComposeDocument(blocks: [Abbildung.leererBlock]), bilder: [:])
        modell.signaturEditor.geaendert?()
        await modell.speichern()
        #expect(modell.fertig == .gespeichert)
        let gespeichert = await attrappe.signaturDokumente
        #expect(gespeichert.count == 1)
        #expect(gespeichert.first.map { composeDocumentToText(document: $0.dokument) } == "")
        #expect(await !attrappe.aufrufe.contains("signaturSetzen"))
    }

    /// The plain-text kind, as on Android (#11776): the text goes to the core
    /// as plain text and the account switches back from formatted.
    @Test func plainSignatureSwitchesBack() async throws {
        let werte = try einstellungen()
        await attrappe.aendern {
            $0.einstellungen = werte
            $0.signaturStand = Signature(kind: .html, text: "Anna", html: "<b>Anna</b>", images: [], textVersion: "Anna", remoteImages: 0, hints: [])
        }
        let modell = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await modell.laden()
        #expect(modell.signatureKind == .html)
        modell.signatureKind = .text
        modell.plainSignature = "Anna Muster"
        await modell.speichern()
        #expect(await attrappe.signaturen == ["Anna Muster"])
        #expect(await attrappe.aufrufe.contains("signaturArtSetzen:text"))
        #expect(await attrappe.signaturDokumente.isEmpty)
    }

    /// The stored area is shown, and only another choice is written.
    @Test func areaIsWrittenOnlyWhenChanged() async throws {
        let settings = try einstellungen()
        await attrappe.aendern { $0.einstellungen = settings }
        let untouched = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await untouched.laden()
        #expect(untouched.area == .business)
        await untouched.speichern()
        #expect(untouched.fertig == .gespeichert)
        #expect(await attrappe.areas.isEmpty)

        let changed = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await changed.laden()
        changed.area = .private
        #expect(await attrappe.areas.isEmpty, "applies with Speichern")
        await changed.speichern()
        let areas = await attrappe.areas
        #expect(areas.map(\.accountId) == ["k"])
        #expect(areas.map(\.area) == [.private])
    }

    @Test func entfernen() async {
        let modell = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await modell.entfernen()
        #expect(modell.fertig == .entfernt)
    }

    @Test func ohneKontoInDieEinrichtung() async {
        let app = AppModell(quelle: FesteQuelle(attrappe: attrappe))
        await app.starten()
        #expect(app.wurzel == .einrichten)
        await attrappe.aendern { $0.kontenListe = [konto("k")] }
        app.eingerichtet()
        #expect(app.wurzel == .postfach)
    }

    @Test func startfehlerWirdGezeigt() async {
        await attrappe.aendern { $0.fehler["konten"] = .Store(reason: "voll") }
        let app = AppModell(quelle: FesteQuelle(attrappe: attrappe))
        await app.starten()
        #expect(app.startFehler == "Lokaler Speicher: voll")
    }

    @Test func leisteRueckgaengig() async {
        let leiste = Leiste(quelle: FesteQuelle(attrappe: attrappe))
        let verschiebung = await attrappe.verschiebung
        leiste.zeigen(quittung(verschiebung, T.threadsArchived))
        await leiste.rueckgaengig()
        #expect(leiste.eintrag == nil)
        #expect(leiste.bestand == 1)
        #expect(await attrappe.aufrufe == ["rueckgaengig"])
    }

    @Test func aRefusalStaysOthersGo() async throws {
        let leiste = Leiste(quelle: FesteQuelle(attrappe: attrappe), anzeigedauer: .milliseconds(10))
        let refused = RefusedMoves(
            fromFolderId: "k/Spam", toFolderId: "k/Trash", localIds: ["k/Spam/1"], uidvalidity: 1)
        leiste.show("nicht gelöscht", refused: refused)
        try await Task.sleep(for: .milliseconds(300))
        #expect(leiste.eintrag?.refused == refused)
        leiste.zeigen("kurz")
        try await Task.sleep(for: .milliseconds(300))
        #expect(leiste.eintrag == nil)
    }

    /// Bug #2005: the bar offers to try again what the server refused.
    @Test func refusedDeleteCanBeTriedAgain() async {
        let leiste = Leiste(quelle: FesteQuelle(attrappe: attrappe))
        let refused = RefusedMoves(
            fromFolderId: "k/Spam", toFolderId: "k/Trash", localIds: ["k/Spam/1"], uidvalidity: 1)
        leiste.show("1 Nachricht konnte nicht gelöscht werden", refused: refused)
        #expect(leiste.eintrag?.refused == refused)
        await leiste.retryMove()
        #expect(leiste.eintrag == nil)
        #expect(leiste.bestand == 1)
        #expect(await attrappe.aufrufe == ["retryMove:k/Spam/1"])
    }

    @Test func darstellungUeberlebtNeustart() throws {
        let datei = FileManager.default.temporaryDirectory.appending(path: "darstellung-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: datei) }
        Darstellung(datei: datei).setzen(.dunkel)
        #expect(Darstellung(datei: datei).modus == .dunkel)
        #expect(try String(contentsOf: datei, encoding: .utf8) == "dunkel")
    }

    @Test func farbschemaUeberlebtNeustartNebenDerDarstellung() throws {
        let ordner = FileManager.default.temporaryDirectory.appending(path: "farben-\(UUID().uuidString)", directoryHint: .isDirectory)
        defer { try? FileManager.default.removeItem(at: ordner) }
        let datei = ordner.appending(path: "darstellung")
        #expect(Darstellung(datei: datei).schema == .standard)
        Darstellung(datei: datei).setzen(.bienenstock)
        #expect(Darstellung(datei: datei).schema == .bienenstock)
        #expect(Darstellung(datei: datei).modus == .system)
        // Dasselbe Wort wie auf dem Desktop und unter Android.
        let wort = ordner.appending(path: "farbschema")
        #expect(try String(contentsOf: wort, encoding: .utf8) == "bienenstock")
        try Data("unbekannt".utf8).write(to: wort)
        #expect(Darstellung(datei: datei).schema == .standard)
    }
}
