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

    private func leer() -> Schreibblock {
        Abbildung.leererBlock
    }

    private func absatz(_ text: String, art: Blockart = .absatz, zitat: UInt32 = 0, groesse: Schriftgroesse = .normal, fett: Bool = false) -> Schreibblock {
        Schreibblock(art: art, zitat: zitat, groesse: groesse, ausrichtung: .links, laeufe: [
            Lauf(text: text, fett: fett, kursiv: false, unterstrichen: false, durchgestrichen: false, farbe: nil, verweis: nil, bild: nil),
        ])
    }

    // MARK: Rundlauf

    @Test func rundlaufOhneVerlust() {
        let dokument = schreibdokumentAusHtml(html: Self.reich)
        // Die Probe taugt nur, wenn das Dokument die Fälle auch enthält.
        let arten = dokument.bloecke.map(\.art)
        #expect(arten.contains { if case .bewahrt = $0 { true } else { false } })
        #expect(arten.contains { if case .aufzaehlung(1) = $0 { true } else { false } })
        #expect(arten.contains { if case .nummeriert = $0 { true } else { false } })
        #expect(arten.contains { if case .ueberschrift(3) = $0 { true } else { false } })
        #expect(dokument.bloecke.contains { $0.zitat == 2 })
        #expect(dokument.bloecke.contains { $0.ausrichtung == .mitte })
        #expect(dokument.bloecke.flatMap(\.laeufe).contains { $0.bild != nil })
        #expect(dokument.bloecke.flatMap(\.laeufe).contains { $0.text.contains("\n") })
        #expect(dokument.bloecke.flatMap(\.laeufe).contains { $0.farbe != nil && $0.text == "rot" })

        let text = Abbildung.aufbauen(dokument, bilder: ["bild.eins@rustymail": Self.pixel])
        #expect(Abbildung.lesen(text, endform: Abbildung.endform(dokument)) == dokument)
    }

    @Test func rundlaufMitGroessenUndLeeremSchluss() {
        let dokument = Schreibdokument(bloecke: [
            absatz("klein", groesse: .klein),
            leer(),
            absatz("groß", groesse: .gross, fett: true),
            absatz("Punkt", art: .nummeriert(ebene: 2), zitat: 1),
            Schreibblock(art: .nummeriert(ebene: 2), zitat: 1, groesse: .normal, ausrichtung: .rechts, laeufe: []),
        ])
        let text = Abbildung.aufbauen(dokument, bilder: [:])
        #expect(text.string == "klein\n\ngroß\nPunkt\n")
        #expect(Abbildung.lesen(text, endform: Abbildung.endform(dokument)) == dokument)
    }

    @Test func rundlaufUeberDieSteuerung() {
        let dokument = schreibdokumentAusHtml(html: Self.reich)
        let steuerung = EditorSteuerung()
        steuerung.laden(dokument, bilder: [:])
        #expect(steuerung.dokument() == dokument)
        #expect(schreibdokumentAlsHtml(dokument: steuerung.dokument()) == schreibdokumentAlsHtml(dokument: dokument))
    }

    @Test func darstellungFolgtDerForm() {
        let dokument = schreibdokumentAusHtml(html: "<h1>Titel</h1><p><b>fett</b></p><blockquote><p>alt</p></blockquote>")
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
        Abbildung.aufbauen(schreibdokumentAusHtml(html: html), bilder: [:])
    }

    /// Absätze ohne die Leerabsätze, die der Kern zwischen zwei `<p>` setzt.
    private func absaetze(_ texte: String...) -> NSMutableAttributedString {
        Abbildung.aufbauen(Schreibdokument(bloecke: texte.map { absatz($0) }), bilder: [:])
    }

    private func bereich(_ text: NSAttributedString, _ stueck: String) -> NSRange {
        (text.string as NSString).range(of: stueck)
    }

    @Test func fettSchaltetUmUndZurueck() {
        let text = absaetze("Hallo Welt")
        let welt = bereich(text, "Welt")
        #expect(Bearbeitung.umschalten(text, welt, .fett))
        let mitte = Abbildung.lesen(text)
        #expect(mitte.bloecke[0].laeufe.map(\.fett) == [false, true])
        #expect(mitte.bloecke[0].laeufe.map(\.text) == ["Hallo ", "Welt"])
        #expect(!Bearbeitung.umschalten(text, welt, .fett))
        #expect(Abbildung.lesen(text) == Schreibdokument(bloecke: [absatz("Hallo Welt")]))
    }

    @Test func listeAnUndAus() {
        let text = absaetze("eins", "zwei", "drei")
        var ende: Blockform?
        let beide = NSRange(location: 0, length: bereich(text, "zwei").upperBound)
        Bearbeitung.absatzformSetzen(text, beide, .aufzaehlung, endform: &ende)
        #expect(Abbildung.lesen(text).bloecke.map(\.art) == [.aufzaehlung(ebene: 0), .aufzaehlung(ebene: 0), .absatz])
        #expect(Bearbeitung.einruecken(text, bereich(text, "zwei"), 1, endform: &ende))
        #expect(Abbildung.lesen(text).bloecke[1].art == .aufzaehlung(ebene: 1))
        Bearbeitung.absatzformSetzen(text, beide, .nummeriert, endform: &ende)
        #expect(Abbildung.lesen(text).bloecke.map(\.art) == [.nummeriert(ebene: 0), .nummeriert(ebene: 1), .absatz])
        // Derselbe Knopf noch einmal: wieder Absätze.
        Bearbeitung.absatzformSetzen(text, beide, .nummeriert, endform: &ende)
        #expect(Abbildung.lesen(text).bloecke.map(\.art) == [.absatz, .absatz, .absatz])
    }

    @Test func dreifachGetippterAbsatzAendertNurIhn() {
        let text = absaetze("eins", "zwei")
        var ende: Blockform?
        // „eins\n“ — wie ein dreifaches Tippen es wählt.
        Bearbeitung.absatzformSetzen(text, NSRange(location: 0, length: 5), .ueberschrift(2), endform: &ende)
        #expect(Abbildung.lesen(text).bloecke.map(\.art) == [.ueberschrift(stufe: 2), .absatz])
    }

    @Test func zitatGroesseAusrichtung() {
        let text = absaetze("eins", "zwei")
        var ende: Blockform?
        let alles = NSRange(location: 0, length: text.length)
        Bearbeitung.zitatUmschalten(text, alles, endform: &ende)
        Bearbeitung.groesseSetzen(text, alles, .klein, endform: &ende)
        Bearbeitung.ausrichtungSetzen(text, bereich(text, "zwei"), .mitte, endform: &ende)
        let dokument = Abbildung.lesen(text)
        #expect(dokument.bloecke.map(\.zitat) == [1, 1])
        #expect(dokument.bloecke.map(\.groesse) == [.klein, .klein])
        #expect(dokument.bloecke.map(\.ausrichtung) == [.links, .mitte])
        Bearbeitung.zitatUmschalten(text, alles, endform: &ende)
        #expect(Abbildung.lesen(text).bloecke.map(\.zitat) == [0, 0])
    }

    @Test func verweisNurMitSicheremZiel() {
        let text = absaetze("hier klicken")
        let hier = bereich(text, "hier")
        #expect(!Bearbeitung.verweisSetzen(text, hier, "javascript:alert(1)"))
        #expect(Bearbeitung.verweisSetzen(text, hier, "www.example.org"))
        #expect(Abbildung.lesen(text).bloecke[0].laeufe[0].verweis == "https://www.example.org")
        #expect(Bearbeitung.verweisVervollstaendigen("anna@example.org") == "mailto:anna@example.org")
        #expect(Bearbeitung.verweisVervollstaendigen("data:text/html,x") == nil)
        #expect(Bearbeitung.verweisVervollstaendigen("zwei worte.de") == nil)
    }

    @Test func formatierungEntfernenLaesstLinksUndListen() {
        let text = text("<h2><b>Titel</b></h2><ul><li><a href=\"https://x.de\"><i>link</i></a></li></ul>")
        var ende: Blockform?
        Bearbeitung.formatierungEntfernen(text, NSRange(location: 0, length: text.length), endform: &ende)
        let dokument = Abbildung.lesen(text)
        #expect(dokument.bloecke[0].art == .absatz)
        #expect(dokument.bloecke[0].laeufe[0].fett == false)
        #expect(dokument.bloecke[1].art == .aufzaehlung(ebene: 0))
        #expect(dokument.bloecke[1].laeufe[0].kursiv == false)
        #expect(dokument.bloecke[1].laeufe[0].verweis == "https://x.de")
    }

    @Test func tippenHinterEinemLinkVerlaengertIhnNicht() {
        let text = text("<p><a href=\"https://x.de\">link</a> und</p>")
        let mitten = Bearbeitung.tippattribute(text, 2, endform: nil)
        #expect(mitten[.rmVerweis] as? String == "https://x.de")
        let dahinter = Bearbeitung.tippattribute(text, 4, endform: nil)
        #expect(dahinter[.rmVerweis] == nil)
        let fett = Bearbeitung.tippattributeUmschalten(dahinter, .fett)
        #expect(fett[.rmFett] as? Bool == true)
    }

    @Test func nummernWieImKern() {
        let dokument = schreibdokumentAusHtml(html: "<ol><li>a</li><li>b<ol><li>b1</li><li>b2</li></ol></li><li>c</li></ol><p>x</p><ol><li>neu</li></ol>")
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
        let dokument = Schreibdokument(bloecke: [absatz("Hallo Welt"), absatz("zwei")])
        let steuerung = EditorSteuerung()
        steuerung.laden(dokument, bilder: [:])
        steuerung.auswahl = NSRange(location: 6, length: 4)
        steuerung.merkmal(.fett)
        steuerung.absatzform(.aufzaehlung)
        #expect(steuerung.dokument().bloecke[0].art == .aufzaehlung(ebene: 0))
        steuerung.zurueck()
        #expect(steuerung.dokument().bloecke[0].art == .absatz)
        #expect(steuerung.dokument().bloecke[0].laeufe.count == 2)
        steuerung.zurueck()
        #expect(steuerung.dokument() == dokument)
        steuerung.vor()
        #expect(steuerung.dokument().bloecke[0].laeufe.map(\.fett) == [false, true])
    }

    @Test func eingefuegtesHtmlGehtDurchDenKern() {
        let steuerung = EditorSteuerung()
        steuerung.laden(Schreibdokument(bloecke: [leer()]), bilder: [:])
        steuerung.htmlEinfuegen("""
        <p><b>fett</b> und <a href="https://x.de">link</a></p><script>alert(1)</script>\
        <p><img src="data:image/png;base64,\(Self.pixel.base64EncodedString())" alt="p"></p>
        """)
        let dokument = steuerung.dokument()
        let laeufe = dokument.bloecke.flatMap(\.laeufe)
        #expect(laeufe.contains { $0.fett && $0.text == "fett" })
        #expect(laeufe.contains { $0.verweis == "https://x.de" })
        #expect(!schreibdokumentAlsText(dokument: dokument).contains("alert"))
        let bild = laeufe.first { $0.bild != nil }?.bild
        #expect(bild != nil)
        let neue = steuerung.neueBilderNehmen()
        #expect(neue.map(\.contentId) == [bild?.contentId])
        #expect(steuerung.neueBilderNehmen().isEmpty)
    }

    @Test func einfuegenInEinenListenpunktLaesstIhnListe() {
        let steuerung = EditorSteuerung()
        steuerung.laden(schreibdokumentAusHtml(html: "<ul><li>Punkt</li></ul>"), bilder: [:])
        steuerung.auswahl = NSRange(location: 0, length: 0)
        steuerung.htmlEinfuegen("<p>Neu</p>")
        let dokument = steuerung.dokument()
        #expect(dokument.bloecke.count == 1)
        #expect(dokument.bloecke[0].art == .aufzaehlung(ebene: 0))
        #expect(schreibdokumentAlsText(dokument: dokument).contains("NeuPunkt"))
    }

    @Test func bildEinfuegenUndLesen() throws {
        let steuerung = EditorSteuerung()
        steuerung.laden(Schreibdokument(bloecke: [absatz("vorher nachher")]), bilder: [:])
        steuerung.auswahl = NSRange(location: 7, length: 0)
        let eingebettet = try bildVorbereiten(datei: Datei(dateiname: "punkt.png", medientyp: nil, inhalt: Self.pixel))
        steuerung.bildEinfuegen(eingebettet)
        let laeufe = steuerung.dokument().bloecke[0].laeufe
        #expect(laeufe.count == 3)
        #expect(laeufe[1].bild == eingebettet.inline)
        #expect(steuerung.bilder[eingebettet.bild.contentId] == Self.pixel)
        #expect(steuerung.neueBilderNehmen() == [eingebettet.bild])
    }

    @Test func linkOhneAuswahlSetztDieAdresseAlsText() {
        let steuerung = EditorSteuerung()
        steuerung.laden(Schreibdokument(bloecke: [absatz("Siehe ")]), bilder: [:])
        steuerung.auswahl = NSRange(location: 6, length: 0)
        steuerung.verweisFragen()
        guard let frage = steuerung.verweisFrage else {
            Issue.record("Keine Frage nach dem Link")
            return
        }
        #expect(frage.ziel.isEmpty)
        #expect(steuerung.verweisSetzen(frage, ziel: "rustymail.example"))
        let laeufe = steuerung.dokument().bloecke[0].laeufe
        #expect(laeufe.last?.text == "rustymail.example")
        #expect(laeufe.last?.verweis == "https://rustymail.example")
    }

    @Test func grossesFotoWirdKleinesJpeg() {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let bild = UIGraphicsImageRenderer(size: CGSize(width: 3000, height: 1000), format: format).image { ctx in
            UIColor.red.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: 3000, height: 1000))
        }
        let datei = Bildvorbereitung.datei(bild.pngData() ?? Data(), name: "Foto.png")
        #expect(datei.dateiname == "Foto.jpg")
        #expect(datei.inhalt.starts(with: [0xFF, 0xD8, 0xFF]))
        #expect(UIImage(data: datei.inhalt).map { $0.size.width * $0.scale } == 2048)
        let png = Bildvorbereitung.datei(Self.pixel, name: "p.png")
        #expect(png.inhalt == Self.pixel)
    }
}

@MainActor
@Suite("Schreiben formatiert")
struct FormatiertSchreibenTests {
    let attrappe = Attrappe()

    private func vorlage(art: Schreibart = .neu, formatiert: Bool = true, zitat: Zitat? = nil, html: Bool = false) -> Schreibvorlage {
        Schreibvorlage(
            kontoId: "k", art: art, entwurfId: "e1", signatur: html ? nil : "-- \nAnna", htmlSignatur: html, formatiert: formatiert,
            bezugNachrichtId: zitat == nil ? nil : "n1", an: [Adresse(name: "Bob", adresse: "b@x.de")], kopie: [],
            betreff: "Hallo", zitat: zitat, anhaenge: []
        )
    }

    private func modell(_ vorlage: Schreibvorlage) async -> SchreibenModell {
        await attrappe.aendern { $0.vorlage = vorlage }
        let modell = SchreibenModell(
            quelle: FesteQuelle(attrappe: attrappe),
            auftrag: .vorlage(kontoId: "k", art: vorlage.art, bezugNachrichtId: vorlage.bezugNachrichtId),
            pause: .milliseconds(10)
        )
        await modell.laden()
        return modell
    }

    @Test func neueMailBeginntMitDemDokument() async {
        let modell = await modell(vorlage())
        #expect(modell.formatiert)
        #expect(modell.editor.dokument() == neuesDokument(signatur: "-- \nAnna"))
        #expect(modell.inhalt?.text == schreibdokumentAlsText(dokument: neuesDokument(signatur: "-- \nAnna")))
    }

    @Test func antwortZitiertFormatiert() async {
        let original = schreibdokumentAusHtml(html: "<ul><li><b>Punkt</b></li></ul><table><tr><td>T</td></tr></table>")
        let zitat = Zitat(von: Adresse(name: "Bob", adresse: "b@x.de"), an: [], kopie: [], betreff: "Hallo", gesendetAm: 0, text: "> Punkt", dokument: original)
        let modell = await modell(vorlage(art: .antworten, zitat: zitat))
        let dokument = modell.editor.dokument()
        let zitiert = dokument.bloecke.filter { $0.zitat == 1 }
        #expect(zitiert.contains { $0.art == .aufzaehlung(ebene: 0) && $0.laeufe.first?.fett == true })
        #expect(zitiert.contains { if case .bewahrt = $0.art { true } else { false } })
        #expect(dokument.bloecke.contains { $0.zitat == 0 && $0.laeufe.first?.text.hasPrefix("Am ") == true })
    }

    @Test func sichernNimmtDasDokumentUndDieBilder() async throws {
        let modell = await modell(vorlage())
        modell.editor.auswahl = NSRange(location: 0, length: 0)
        modell.editor.htmlEinfuegen("<p><b>Wichtig</b></p>")
        modell.editor.bildEinfuegen(try bildVorbereiten(datei: Datei(dateiname: "p.png", medientyp: nil, inhalt: EditorTests.pixel)))
        try? await Task.sleep(for: .milliseconds(80))
        await bisRuhig()
        let gespeichert = await attrappe.gespeichert
        #expect(gespeichert.count == 1)
        #expect(gespeichert.last?.inhalt.dokument == modell.editor.dokument())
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
        #expect(modell.inhalt?.dokument == nil)
        let text = modell.inhalt?.text ?? ""
        #expect(text.hasPrefix("- eins"))
        modell.schreibweiseWechseln(formatiert: true)
        #expect(modell.formatiert)
        #expect(modell.editor.dokument() == schreibdokumentAusText(text: text))
    }

    @Test func formatierterEntwurfOeffnetMitBildern() async throws {
        let eingebettet = try bildVorbereiten(datei: Datei(dateiname: "p.png", medientyp: nil, inhalt: EditorTests.pixel))
        var dokument = schreibdokumentAusHtml(html: "<p><i>weiter</i></p>")
        dokument.bloecke[0].laeufe.append(Lauf(text: "\u{FFFC}", fett: false, kursiv: false, unterstrichen: false, durchgestrichen: false, farbe: nil, verweis: nil, bild: eingebettet.inline))
        var stand = inhalt(text: "weiter")
        stand.dokument = dokument
        let entwurf = Entwurf(id: "e1", stand: 3, inhalt: stand, anhaenge: [], bilder: [eingebettet.bild], verliertFormatierung: false, versandUnklarSeit: nil)
        await attrappe.aendern { $0.entwurf = entwurf }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .entwurf(ordnerId: "k/Entwuerfe", schluessel: "1"), pause: .milliseconds(10))
        await modell.laden()
        #expect(modell.formatiert)
        #expect(modell.editor.dokument() == dokument)
        #expect(modell.editor.bilder[eingebettet.bild.contentId] == EditorTests.pixel)
        // Unverändert wieder zu: kein neuer Stand.
        await modell.sichernOderMelden()
        #expect(await attrappe.gespeichert.isEmpty)
    }

    @Test func htmlSignaturLaesstSichAbschalten() async {
        await attrappe.aendern {
            $0.signaturStand = Signatur(art: .html, text: nil, html: "<b>Anna</b>", bilder: [], textfassung: "Anna", fremdeBilder: 0, hinweise: [])
        }
        let modell = await modell(vorlage(html: true))
        #expect(modell.htmlSignatur?.html == "<b>Anna</b>")
        #expect(modell.inhalt?.mitSignatur == true)
        modell.signaturMitsenden(false)
        #expect(modell.inhalt?.mitSignatur == false)
    }

    @Test func kontoSchreibweiseUndUnberuehrteSignatur() async throws {
        var formular = Kontoformular(adresse: "anna@example.org", passwort: "x", imapHost: "imap.example.org", smtpHost: "smtp.example.org")
        formular.imapPort = "993"
        let werte = Kontoeinstellungen(id: "k", beschriftung: "Arbeit", adresse: "anna@example.org", absendername: nil,
                                       protokoll: .imap, verbindung: try entwurf(aus: formular).verbindung, signatur: "Anna")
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
        let werte = Kontoeinstellungen(id: "k", beschriftung: "Arbeit", adresse: "anna@example.org", absendername: nil,
                                       protokoll: .imap, verbindung: try entwurf(aus: formular).verbindung, signatur: nil)
        await attrappe.aendern { $0.einstellungen = werte }
        let modell = KontoModell(quelle: FesteQuelle(attrappe: attrappe), kontoId: "k")
        await modell.laden()
        await modell.signaturHtmlEinsetzen("<table><tr><td><b>Anna</b></td><td>Firma</td></tr></table><p>Gruß</p>")
        #expect(modell.signaturHinweise == ["Bereinigt."])
        let dokument = modell.signaturEditor.dokument()
        #expect(dokument.bloecke.contains { if case .bewahrt = $0.art { true } else { false } })
        #expect(dokument.bloecke.contains { $0.laeufe.first?.text == "Gruß" })
        #expect(!modell.signaturGeaendert)
    }
}
