import Foundation
import Testing
import UIKit
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Der Editor (#11456): Die Wahrheit ist das Dokument des Kerns. Was der
/// Editor daraus macht, muss es unverändert zurückgeben — sonst verlöre jedes
/// Öffnen eines Entwurfs etwas.
@MainActor
@Suite("Editor")
struct EditorTests {
    /// Ein PNG mit einem Pixel.
    static let pixel = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")!

    /// Alles, was ein Dokument tragen kann, über den Weg, auf dem es wirklich
    /// entsteht: HTML durch den Kern.
    static let reich = """
    <h1>Titel</h1><h3>Klein</h3>
    <p><b>fett</b> <i>kursiv</i> <u>unter</u> <s>durch</s> <b><i>beides</i></b> \
    <span style="color:#d0021b">rot</span> <a href="https://example.org/a">Link</a></p>
    <ul><li>eins</li><li>zwei<ul><li>tief</li></ul></li></ul>
    <ol><li>erstens</li><li>zweitens</li></ol>
    <blockquote><p>zitiert</p><blockquote><p>doppelt</p></blockquote></blockquote>
    <p style="text-align:center">mitte</p><p style="text-align:right">rechts</p>
    <p>Zeile<br>Umbruch</p>
    <table><tr><td><b>Max</b></td><td>RustyMail</td></tr></table>
    <p>Bild: <img src="cid:bild.eins@rustymail" width="40" height="20" alt="Logo"> danach</p>
    <p>Äöü ß — „Anführung“ 😀</p>
    """

    private func leer() -> ComposeBlock {
        Abbildung.leererBlock
    }

    private func absatz(_ text: String, art: BlockKind = .paragraph, zitat: UInt32 = 0, groesse: FontSize = .normal, fett: Bool = false) -> ComposeBlock {
        ComposeBlock(kind: art, quote: zitat, size: groesse, align: .left, runs: [
            Run(text: text, bold: fett, italic: false, underline: false, strikethrough: false, color: nil, link: nil, image: nil),
        ])
    }

    // MARK: Rundlauf

    @Test func rundlaufOhneVerlust() {
        let dokument = composeDocumentFromHtml(html: Self.reich)
        // Die Probe taugt nur, wenn das Dokument die Fälle auch enthält.
        let arten = dokument.blocks.map(\.kind)
        #expect(arten.contains { if case .preserved = $0 { true } else { false } })
        #expect(arten.contains { if case .bullet(1) = $0 { true } else { false } })
        #expect(arten.contains { if case .numbered = $0 { true } else { false } })
        #expect(arten.contains { if case .heading(3) = $0 { true } else { false } })
        #expect(dokument.blocks.contains { $0.quote == 2 })
        #expect(dokument.blocks.contains { $0.align == .center })
        #expect(dokument.blocks.flatMap(\.runs).contains { $0.image != nil })
        #expect(dokument.blocks.flatMap(\.runs).contains { $0.text.contains("\n") })
        #expect(dokument.blocks.flatMap(\.runs).contains { $0.color != nil && $0.text == "rot" })

        let text = Abbildung.aufbauen(dokument, bilder: ["bild.eins@rustymail": Self.pixel])
        #expect(Abbildung.lesen(text, endform: Abbildung.endform(dokument)) == dokument)
    }

    @Test func rundlaufMitGroessenUndLeeremSchluss() {
        let dokument = ComposeDocument(blocks: [
            absatz("klein", groesse: .small),
            leer(),
            absatz("groß", groesse: .large, fett: true),
            absatz("Punkt", art: .numbered(depth: 2), zitat: 1),
            ComposeBlock(kind: .numbered(depth: 2), quote: 1, size: .normal, align: .right, runs: []),
        ])
        let text = Abbildung.aufbauen(dokument, bilder: [:])
        #expect(text.string == "klein\n\ngroß\nPunkt\n")
        #expect(Abbildung.lesen(text, endform: Abbildung.endform(dokument)) == dokument)
    }

    @Test func rundlaufUeberDieSteuerung() {
        let dokument = composeDocumentFromHtml(html: Self.reich)
        let steuerung = EditorSteuerung()
        steuerung.laden(dokument, bilder: [:])
        #expect(steuerung.dokument() == dokument)
        #expect(composeDocumentToHtml(document: steuerung.dokument()) == composeDocumentToHtml(document: dokument))
    }

    @Test func darstellungFolgtDerForm() {
        let dokument = composeDocumentFromHtml(html: "<h1>Titel</h1><p><b>fett</b></p><blockquote><p>alt</p></blockquote>")
        let text = Abbildung.aufbauen(dokument, bilder: [:])
        let titel = text.attribute(.font, at: 0, effectiveRange: nil) as? UIFont
        #expect(titel?.pointSize == 26)
        let fett = text.attribute(.font, at: 6, effectiveRange: nil) as? UIFont
        #expect(fett?.fontDescriptor.symbolicTraits.contains(.traitBold) == true)
        let stil = text.attribute(.paragraphStyle, at: text.length - 1, effectiveRange: nil) as? NSParagraphStyle
        #expect(stil?.headIndent == Abbildung.zitatEinzug)
    }

    // MARK: Bearbeiten

    private func text(_ html: String) -> NSMutableAttributedString {
        Abbildung.aufbauen(composeDocumentFromHtml(html: html), bilder: [:])
    }

    /// Absätze ohne die Leerabsätze, die der Kern zwischen zwei `<p>` setzt.
    private func absaetze(_ texte: String...) -> NSMutableAttributedString {
        Abbildung.aufbauen(ComposeDocument(blocks: texte.map { absatz($0) }), bilder: [:])
    }

    private func bereich(_ text: NSAttributedString, _ stueck: String) -> NSRange {
        (text.string as NSString).range(of: stueck)
    }

    @Test func fettSchaltetUmUndZurueck() {
        let text = absaetze("Hallo Welt")
        let welt = bereich(text, "Welt")
        #expect(Bearbeitung.umschalten(text, welt, .fett))
        let mitte = Abbildung.lesen(text)
        #expect(mitte.blocks[0].runs.map(\.bold) == [false, true])
        #expect(mitte.blocks[0].runs.map(\.text) == ["Hallo ", "Welt"])
        #expect(!Bearbeitung.umschalten(text, welt, .fett))
        #expect(Abbildung.lesen(text) == ComposeDocument(blocks: [absatz("Hallo Welt")]))
    }

    @Test func listeAnUndAus() {
        let text = absaetze("eins", "zwei", "drei")
        var ende: Blockform?
        let beide = NSRange(location: 0, length: bereich(text, "zwei").upperBound)
        Bearbeitung.absatzformSetzen(text, beide, .aufzaehlung, endform: &ende)
        #expect(Abbildung.lesen(text).blocks.map(\.kind) == [.bullet(depth: 0), .bullet(depth: 0), .paragraph])
        #expect(Bearbeitung.einruecken(text, bereich(text, "zwei"), 1, endform: &ende))
        #expect(Abbildung.lesen(text).blocks[1].kind == .bullet(depth: 1))
        Bearbeitung.absatzformSetzen(text, beide, .nummeriert, endform: &ende)
        #expect(Abbildung.lesen(text).blocks.map(\.kind) == [.numbered(depth: 0), .numbered(depth: 1), .paragraph])
        // Derselbe Knopf noch einmal: wieder Absätze.
        Bearbeitung.absatzformSetzen(text, beide, .nummeriert, endform: &ende)
        #expect(Abbildung.lesen(text).blocks.map(\.kind) == [.paragraph, .paragraph, .paragraph])
    }

    @Test func dreifachGetippterAbsatzAendertNurIhn() {
        let text = absaetze("eins", "zwei")
        var ende: Blockform?
        // „eins\n“ — wie ein dreifaches Tippen es wählt.
        Bearbeitung.absatzformSetzen(text, NSRange(location: 0, length: 5), .ueberschrift(2), endform: &ende)
        #expect(Abbildung.lesen(text).blocks.map(\.kind) == [.heading(level: 2), .paragraph])
    }

    @Test func zitatGroesseAusrichtung() {
        let text = absaetze("eins", "zwei")
        var ende: Blockform?
        let alles = NSRange(location: 0, length: text.length)
        Bearbeitung.zitatUmschalten(text, alles, endform: &ende)
        Bearbeitung.groesseSetzen(text, alles, .small, endform: &ende)
        Bearbeitung.ausrichtungSetzen(text, bereich(text, "zwei"), .center, endform: &ende)
        let dokument = Abbildung.lesen(text)
        #expect(dokument.blocks.map(\.quote) == [1, 1])
        #expect(dokument.blocks.map(\.size) == [.small, .small])
        #expect(dokument.blocks.map(\.align) == [.left, .center])
        Bearbeitung.zitatUmschalten(text, alles, endform: &ende)
        #expect(Abbildung.lesen(text).blocks.map(\.quote) == [0, 0])
    }

    @Test func verweisNurMitSicheremZiel() {
        let text = absaetze("hier klicken")
        let hier = bereich(text, "hier")
        #expect(!Bearbeitung.verweisSetzen(text, hier, "javascript:alert(1)"))
        #expect(Bearbeitung.verweisSetzen(text, hier, "www.example.org"))
        #expect(Abbildung.lesen(text).blocks[0].runs[0].link == "https://www.example.org")
        #expect(Bearbeitung.verweisVervollstaendigen("anna@example.org") == "mailto:anna@example.org")
        #expect(Bearbeitung.verweisVervollstaendigen("data:text/html,x") == nil)
        #expect(Bearbeitung.verweisVervollstaendigen("zwei worte.example") == nil)
    }

    @Test func formatierungEntfernenLaesstLinksUndListen() {
        let text = text("<h2><b>Titel</b></h2><ul><li><a href=\"https://x.example\"><i>link</i></a></li></ul>")
        var ende: Blockform?
        Bearbeitung.formatierungEntfernen(text, NSRange(location: 0, length: text.length), endform: &ende)
        let dokument = Abbildung.lesen(text)
        #expect(dokument.blocks[0].kind == .paragraph)
        #expect(dokument.blocks[0].runs[0].bold == false)
        #expect(dokument.blocks[1].kind == .bullet(depth: 0))
        #expect(dokument.blocks[1].runs[0].italic == false)
        #expect(dokument.blocks[1].runs[0].link == "https://x.example")
    }

    @Test func tippenHinterEinemLinkVerlaengertIhnNicht() {
        let text = text("<p><a href=\"https://x.example\">link</a> und</p>")
        let mitten = Bearbeitung.tippattribute(text, 2, endform: nil)
        #expect(mitten[.rmVerweis] as? String == "https://x.example")
        let dahinter = Bearbeitung.tippattribute(text, 4, endform: nil)
        #expect(dahinter[.rmVerweis] == nil)
        let fett = Bearbeitung.tippattributeUmschalten(dahinter, .fett)
        #expect(fett[.rmFett] as? Bool == true)
    }

    @Test func nummernWieImKern() {
        let dokument = composeDocumentFromHtml(html: "<ol><li>a</li><li>b<ol><li>b1</li><li>b2</li></ol></li><li>c</li></ol><p>x</p><ol><li>neu</li></ol>")
        let text = Abbildung.aufbauen(dokument, bilder: [:])
        let s = text.string as NSString
        func nummer(_ stueck: String) -> Int {
            let stelle = s.range(of: stueck).location
            return Absatzfragment.nummer(in: text, absatzAnfang: stelle, form: Abbildung.blockform(text, stelle))
        }
        #expect(nummer("a") == 1)
        #expect(nummer("b1") == 1)
        #expect(nummer("b2") == 2)
        #expect(nummer("c") == 3)
        #expect(nummer("neu") == 1)
    }

    // MARK: Steuerung: Rückgängig, Einfügen, Bilder

    @Test func leisteGehtRueckgaengig() {
        let dokument = ComposeDocument(blocks: [absatz("Hallo Welt"), absatz("zwei")])
        let steuerung = EditorSteuerung()
        steuerung.laden(dokument, bilder: [:])
        steuerung.auswahl = NSRange(location: 6, length: 4)
        steuerung.merkmal(.fett)
        steuerung.absatzform(.aufzaehlung)
        #expect(steuerung.dokument().blocks[0].kind == .bullet(depth: 0))
        steuerung.zurueck()
        #expect(steuerung.dokument().blocks[0].kind == .paragraph)
        #expect(steuerung.dokument().blocks[0].runs.count == 2)
        steuerung.zurueck()
        #expect(steuerung.dokument() == dokument)
        steuerung.vor()
        #expect(steuerung.dokument().blocks[0].runs.map(\.bold) == [false, true])
    }

    @Test func eingefuegtesHtmlGehtDurchDenKern() {
        let steuerung = EditorSteuerung()
        steuerung.laden(ComposeDocument(blocks: [leer()]), bilder: [:])
        steuerung.htmlEinfuegen("""
        <p><b>fett</b> und <a href="https://x.example">link</a></p><script>alert(1)</script>\
        <p><img src="data:image/png;base64,\(Self.pixel.base64EncodedString())" alt="p"></p>
        """)
        let dokument = steuerung.dokument()
        let laeufe = dokument.blocks.flatMap(\.runs)
        #expect(laeufe.contains { $0.bold && $0.text == "fett" })
        #expect(laeufe.contains { $0.link == "https://x.example" })
        #expect(!composeDocumentToText(document: dokument).contains("alert"))
        let bild = laeufe.first { $0.image != nil }?.image
        #expect(bild != nil)
        let neue = steuerung.neueBilderNehmen()
        #expect(neue.map(\.contentId) == [bild?.contentId])
        #expect(steuerung.neueBilderNehmen().isEmpty)
    }

    @Test func einfuegenInEinenListenpunktLaesstIhnListe() {
        let steuerung = EditorSteuerung()
        steuerung.laden(composeDocumentFromHtml(html: "<ul><li>Punkt</li></ul>"), bilder: [:])
        steuerung.auswahl = NSRange(location: 0, length: 0)
        steuerung.htmlEinfuegen("<p>Neu</p>")
        let dokument = steuerung.dokument()
        #expect(dokument.blocks.count == 1)
        #expect(dokument.blocks[0].kind == .bullet(depth: 0))
        #expect(composeDocumentToText(document: dokument).contains("NeuPunkt"))
    }

    @Test func bildEinfuegenUndLesen() throws {
        let steuerung = EditorSteuerung()
        steuerung.laden(ComposeDocument(blocks: [absatz("vorher nachher")]), bilder: [:])
        steuerung.auswahl = NSRange(location: 7, length: 0)
        let eingebettet = try prepareImage(file: DraftFile(fileName: "punkt.png", mediaType: nil, content: Self.pixel))
        steuerung.bildEinfuegen(eingebettet)
        let laeufe = steuerung.dokument().blocks[0].runs
        #expect(laeufe.count == 3)
        #expect(laeufe[1].image == eingebettet.inline)
        #expect(steuerung.bilder[eingebettet.image.contentId] == Self.pixel)
        #expect(steuerung.neueBilderNehmen() == [eingebettet.image])
    }

    @Test func linkOhneAuswahlSetztDieAdresseAlsText() async {
        let steuerung = EditorSteuerung()
        steuerung.laden(ComposeDocument(blocks: [absatz("Siehe ")]), bilder: [:])
        steuerung.auswahl = NSRange(location: 6, length: 0)
        steuerung.copiedAddress = { nil }
        await steuerung.verweisFragen()
        guard let frage = steuerung.verweisFrage else {
            Issue.record("Keine Frage nach dem Link")
            return
        }
        #expect(frage.ziel.isEmpty)
        #expect(frage.suggestion == nil)
        #expect(steuerung.verweisSetzen(frage, ziel: "rustymail.example"))
        let laeufe = steuerung.dokument().blocks[0].runs
        #expect(laeufe.last?.text == "rustymail.example")
        #expect(laeufe.last?.link == "https://rustymail.example")
    }

    /// As on the desktop: the selection names its target, without one the
    /// clipboard does; a link that is there stays, and nothing is linked yet.
    @Test func theLinkDialogSuggestsAnAddress() async {
        let steuerung = EditorSteuerung()
        steuerung.laden(ComposeDocument(blocks: [absatz("Siehe www.beispiel.example hier")]), bilder: [:])
        steuerung.copiedAddress = { "anna@beispiel.example" }
        func asked(_ location: Int, _ length: Int) async -> EditorSteuerung.VerweisFrage? {
            steuerung.auswahl = NSRange(location: location, length: length)
            await steuerung.verweisFragen()
            return steuerung.verweisFrage
        }
        #expect(await asked(6, 20)?.suggestion == "https://www.beispiel.example")
        #expect(await asked(27, 4)?.suggestion == nil, "ordinary text, and the clipboard does not matter")
        #expect(steuerung.dokument().blocks[0].runs.allSatisfy { $0.link == nil })
        let copied = await asked(0, 0)
        #expect(copied?.suggestion == "mailto:anna@beispiel.example")
        #expect(copied?.ziel == "", "no link to remove")
        steuerung.copiedAddress = { "Bis morgen" }
        #expect(await asked(0, 0)?.suggestion == nil)

        steuerung.copiedAddress = { "anna@beispiel.example" }
        if let frage = await asked(6, 20) { #expect(steuerung.verweisSetzen(frage, ziel: "https://anders.example")) }
        let there = await asked(10, 0)
        #expect(there?.ziel == "https://anders.example")
        #expect(there?.suggestion == nil)
    }

    @Test func grossesFotoWirdKleinesJpeg() {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let bild = UIGraphicsImageRenderer(size: CGSize(width: 3000, height: 1000), format: format).image { ctx in
            UIColor.red.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: 3000, height: 1000))
        }
        let datei = Bildvorbereitung.datei(bild.pngData() ?? Data(), name: "Foto.png")
        #expect(datei.fileName == "Foto.jpg")
        #expect(datei.content.starts(with: [0xFF, 0xD8, 0xFF]))
        #expect(UIImage(data: datei.content).map { $0.size.width * $0.scale } == 2048)
        let png = Bildvorbereitung.datei(Self.pixel, name: "p.png")
        #expect(png.content == Self.pixel)
    }
}

@MainActor
@Suite("Schreiben formatiert")
struct FormatiertSchreibenTests {
    let attrappe = Attrappe()

    private func vorlage(art: ComposeKind = .new, formatiert: Bool = true, zitat: Quote? = nil, html: Bool = false) -> ComposeTemplate {
        ComposeTemplate(
            accountId: "k", kind: art, draftId: "e1", signature: html ? nil : "-- \nAnna", htmlSignature: html, formatted: formatiert,
            referenceLocalId: zitat == nil ? nil : "n1", to: [Address(name: "Bob", address: "b@x.example")], cc: [],
            subject: "Hallo", quote: zitat, attachments: []
        )
    }

    private func modell(_ vorlage: ComposeTemplate) async -> SchreibenModell {
        await attrappe.aendern { $0.vorlage = vorlage }
        let modell = SchreibenModell(
            quelle: FesteQuelle(attrappe: attrappe),
            auftrag: .vorlage(kontoId: "k", art: vorlage.kind, bezugNachrichtId: vorlage.referenceLocalId),
            pause: .milliseconds(10)
        )
        await modell.laden()
        return modell
    }

    @Test func neueMailBeginntMitDemDokument() async {
        let modell = await modell(vorlage())
        #expect(modell.formatiert)
        #expect(modell.editor.dokument() == newDocument(signature: "-- \nAnna"))
        #expect(modell.inhalt?.text == composeDocumentToText(document: newDocument(signature: "-- \nAnna")))
    }

    @Test func antwortZitiertFormatiert() async {
        let original = composeDocumentFromHtml(html: "<ul><li><b>Punkt</b></li></ul><table><tr><td>T</td></tr></table>")
        let zitat = Quote(from: Address(name: "Bob", address: "b@x.example"), to: [], cc: [], subject: "Hallo", sentAt: 0, text: "> Punkt", document: original)
        let modell = await modell(vorlage(art: .reply, zitat: zitat))
        let dokument = modell.editor.dokument()
        let zitiert = dokument.blocks.filter { $0.quote == 1 }
        #expect(zitiert.contains { $0.kind == .bullet(depth: 0) && $0.runs.first?.bold == true })
        #expect(zitiert.contains { if case .preserved = $0.kind { true } else { false } })
        #expect(dokument.blocks.contains { $0.quote == 0 && $0.runs.first?.text.hasPrefix("Am ") == true })
    }

    @Test func sichernNimmtDasDokumentUndDieBilder() async throws {
        let modell = await modell(vorlage())
        modell.editor.auswahl = NSRange(location: 0, length: 0)
        modell.editor.htmlEinfuegen("<p><b>Wichtig</b></p>")
        modell.editor.bildEinfuegen(try prepareImage(file: DraftFile(fileName: "p.png", mediaType: nil, content: EditorTests.pixel)))
        try? await Task.sleep(for: .milliseconds(80))
        await bisRuhig()
        let gespeichert = await attrappe.gespeichert
        #expect(gespeichert.count == 1)
        #expect(gespeichert.last?.inhalt.document == modell.editor.dokument())
        #expect(gespeichert.last?.inhalt.text.hasPrefix("Wichtig") == true)
        let aufrufe = await attrappe.aufrufe
        #expect(aufrufe.suffix(2) == ["entwurfSpeichern", "entwurfBilderAblegen"])
        #expect(await attrappe.abgelegteBilder.first?.count == 1)
        // Nichts geändert: nichts zu sichern, auch kein Bild ein zweites Mal.
        await modell.sichernOderMelden()
        #expect(await attrappe.gespeichert.count == 1)
    }

    @Test func umschaltenNurTextUndZurueck() async {
        let modell = await modell(vorlage())
        modell.editor.htmlEinfuegen("<ul><li><b>eins</b></li></ul>")
        modell.schreibweiseWechseln(formatiert: false)
        #expect(!modell.formatiert)
        #expect(modell.inhalt?.document == nil)
        let text = modell.inhalt?.text ?? ""
        #expect(text.hasPrefix("- eins"))
        modell.schreibweiseWechseln(formatiert: true)
        #expect(modell.formatiert)
        #expect(modell.editor.dokument() == composeDocumentFromText(text: text))
    }

    @Test func formatierterEntwurfOeffnetMitBildern() async throws {
        let eingebettet = try prepareImage(file: DraftFile(fileName: "p.png", mediaType: nil, content: EditorTests.pixel))
        var dokument = composeDocumentFromHtml(html: "<p><i>weiter</i></p>")
        dokument.blocks[0].runs.append(Run(text: "\u{FFFC}", bold: false, italic: false, underline: false, strikethrough: false, color: nil, link: nil, image: eingebettet.inline))
        var stand = inhalt(text: "weiter")
        stand.document = dokument
        let entwurf = Draft(id: "e1", state: 3, content: stand, attachments: [], images: [eingebettet.image], losesFormatting: false, sendingUnclearSince: nil)
        await attrappe.aendern { $0.entwurf = entwurf }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .entwurf(ordnerId: "k/Entwuerfe", schluessel: "1"), pause: .milliseconds(10))
        await modell.laden()
        #expect(modell.formatiert)
        #expect(modell.editor.dokument() == dokument)
        #expect(modell.editor.bilder[eingebettet.image.contentId] == EditorTests.pixel)
        // Unverändert wieder zu: kein neuer Stand.
        await modell.sichernOderMelden()
        #expect(await attrappe.gespeichert.isEmpty)
    }

    @Test func htmlSignaturLaesstSichAbschalten() async {
        await attrappe.aendern {
            $0.signaturStand = Signature(kind: .html, text: nil, html: "<b>Anna</b>", images: [], textVersion: "Anna", remoteImages: 0, hints: [])
        }
        let modell = await modell(vorlage(html: true))
        #expect(modell.htmlSignatur?.html == "<b>Anna</b>")
        #expect(modell.inhalt?.withSignature == true)
        modell.signaturMitsenden(false)
        #expect(modell.inhalt?.withSignature == false)
    }

    @Test func kontoSchreibweiseUndUnberuehrteSignatur() async throws {
        var formular = Kontoformular(adresse: "anna@example.org", passwort: "x", imapHost: "imap.example.org", smtpHost: "smtp.example.org")
        formular.imapPort = "993"
        let werte = AccountSettings(id: "k", label: "Arbeit", address: "anna@example.org", senderName: nil,
                                       protocol: .imap, connection: try entwurf(aus: formular).connection, signature: "Anna", area: .private)
        await attrappe.aendern { $0.einstellungen = werte }
        let modell = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await modell.laden()
        #expect(modell.formatiert)
        modell.formatiert = false
        await modell.speichern()
        #expect(await attrappe.schreibweisen == [false])
        // Die Klartext-Signatur wurde nicht angefasst: Sie bleibt, wie sie ist.
        #expect(await attrappe.signaturDokumente.isEmpty)
    }

    @Test func importierteSignaturStehtImEditor() async throws {
        var formular = Kontoformular(adresse: "anna@example.org", passwort: "x", imapHost: "imap.example.org", smtpHost: "smtp.example.org")
        formular.imapPort = "993"
        let werte = AccountSettings(id: "k", label: "Arbeit", address: "anna@example.org", senderName: nil,
                                       protocol: .imap, connection: try entwurf(aus: formular).connection, signature: nil, area: .private)
        await attrappe.aendern { $0.einstellungen = werte }
        let modell = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await modell.laden()
        await modell.signaturHtmlEinsetzen("<table><tr><td><b>Anna</b></td><td>Firma</td></tr></table><p>Gruß</p>")
        #expect(modell.signaturHinweise == ["Bereinigt."])
        let dokument = modell.signaturEditor.dokument()
        #expect(dokument.blocks.contains { if case .preserved = $0.kind { true } else { false } })
        #expect(dokument.blocks.contains { $0.runs.first?.text == "Gruß" })
        #expect(!modell.signaturGeaendert)
    }
}
