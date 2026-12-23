import Foundation
import SwiftUI
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@Suite("Quittung")
struct QuittungTests {
    private func verschiebung(_ anzahl: UInt32, ids: [String] = ["<a@b>"], ohne: UInt32 = 0) -> MoveReceipt {
        MoveReceipt(fromFolderId: "k/INBOX", toFolderId: "k/Archiv", threads: anzahl, messageIds: ids,
                     withoutId: ohne, keyword: nil, snoozed: false)
    }

    @Test func einzahlUndMehrzahl() {
        #expect(quittung(verschiebung(1), T.threadsArchived).text == "1 Gespräch archiviert")
        #expect(quittung(verschiebung(3), T.threadsDeleted).text == "3 Gespräche gelöscht")
    }

    @Test func ohneMessageIdKeinRueckgaengig() {
        let ergebnis = quittung(verschiebung(1, ids: []), T.threadsArchived)
        #expect(ergebnis.verschiebung == nil)
        #expect(ergebnis.text.contains("nicht zurücknehmbar"))
    }

    @Test func teilweiseOhneKennung() {
        let ergebnis = quittung(verschiebung(3, ohne: 1), T.threadsArchived)
        #expect(ergebnis.verschiebung != nil)
        #expect(ergebnis.text == "3 Gespräche archiviert — 1 davon ohne Message-ID, die bleiben")
    }

    /// The core stopped halfway: undo stays, and the sentence says why.
    @Test func stoppedHalfway() {
        var stopped = verschiebung(2)
        stopped.failure = "Speicher voll"
        let receipt = quittung(stopped, T.threadsArchived)
        #expect(receipt.verschiebung == stopped)
        #expect(receipt.text == "2 Gespräche archiviert — der Rest nicht: Speicher voll")
    }

    @Test func kontoAusOrdner() {
        #expect(kontoKennung(ausOrdner: "abc/INBOX/Rechnungen") == "abc")
    }

    @Test func meldungNenntDenGrund() {
        #expect(errorText(CoreError.InvalidInput(reason: "So nicht.")) == "So nicht.")
        #expect(errorText(CoreError.Unreachable(reason: "Zeitüberschreitung")) == "Postfach nicht erreichbar: Zeitüberschreitung")
    }
}

@Suite("Zeit")
struct ZeitTests {
    let berlin = TimeZone(identifier: "Europe/Berlin")!

    private func am(_ jahr: Int, _ monat: Int, _ tag: Int, _ stunde: Int, _ minute: Int = 0) -> Date {
        var kalender = Calendar(identifier: .gregorian)
        kalender.timeZone = berlin
        return kalender.date(from: DateComponents(year: jahr, month: monat, day: tag, hour: stunde, minute: minute))!
    }

    @Test func vormittagsDreiVorschlaege() {
        // Dienstag, 15.12.2026, 10:00
        let liste = vorschlaege(jetzt: am(2026, 12, 15, 10), zone: berlin)
        #expect(liste.map(\.name) == ["Heute Abend", "Morgen früh", "Nächste Woche"])
        #expect(liste[0].bis == am(2026, 12, 15, 18).millisekunden)
        #expect(liste[2].bis == am(2026, 12, 21, 8).millisekunden)
    }

    @Test func abendsKeinHeuteAbend() {
        let liste = vorschlaege(jetzt: am(2026, 12, 15, 17, 30), zone: berlin)
        #expect(liste.map(\.name) == ["Morgen früh", "Nächste Woche"])
    }

    @Test func sonntagsNurEinmalMontag() {
        let liste = vorschlaege(jetzt: am(2026, 12, 20, 20), zone: berlin)
        #expect(liste.map(\.name) == ["Morgen früh"])
    }

    @Test func freierTagUmAcht() {
        #expect(amTagFrueh(am(2026, 12, 24, 15), zone: berlin) == am(2026, 12, 24, 8).millisekunden)
    }

    @Test func zitatZeitDeutsch() {
        #expect(zitatZeit(am(2026, 12, 15, 9, 5).millisekunden, zone: berlin).contains("15.12.2026"))
    }
}

@Suite("Vorbelegung")
struct VorbelegungTests {
    @Test func adresseMitKommaImNamen() {
        #expect(adresseLesbar(Address(name: "Müller, Anna", address: "a@x.example")) == "\"Müller, Anna\" <a@x.example>")
        #expect(adresseLesbar(Address(name: "Anna", address: "a@x.example")) == "Anna <a@x.example>")
        #expect(adresseLesbar(Address(name: nil, address: "a@x.example")) == "a@x.example")
    }

    @Test func signaturVorZitat() {
        #expect(vorbelegung(signatur: "-- \nAnna", zitat: "> alt") == "\n\n-- \nAnna\n\n> alt")
        #expect(vorbelegung(signatur: nil, zitat: nil) == "")
    }

    @Test func weiterleitungMitKopf() {
        let zitat = Quote(
            from: Address(name: "Bob", address: "b@x.example"), to: [Address(name: nil, address: "a@x.example")], cc: [],
            subject: "Hallo", sentAt: 0, text: "Text", document: ComposeDocument(blocks: [])
        )
        let text = zitatEinleiten(.forward, zitat, zone: TimeZone(identifier: "UTC")!)
        #expect(text.hasPrefix("---------- Weitergeleitete Nachricht ----------\nVon: Bob <b@x.example>\n"))
        #expect(text.hasSuffix("An: a@x.example\n\nText"))
        #expect(zitatEinleiten(.reply, zitat).hasPrefix("Am "))
    }

    @Test func nurSignaturIstKeinText() {
        #expect(ohneEigenenText(.new, "\n\n-- \nAnna"))
        #expect(!ohneEigenenText(.reply, "\n\n-- \nAnna"))
        #expect(ohneInhalt(inhalt(text: "\n\n-- \nAnna")))
        #expect(!ohneInhalt(inhalt(betreff: "Nur Betreff")))
    }
}

@Suite("Zeile")
struct ZeileTests {
    private func von(_ beteiligte: [String]) -> ThreadSummary {
        var eine = zeile("1")
        eine.participants = beteiligte
        return eine
    }

    /// Bug #1929: Der Kern nennt Entwürfe schon „An: …“.
    @Test func derKernSetztDasAn() {
        #expect(beteiligteLesbar(von(["An: Eva Klein, Max M."]), entwurf: true) == "An: Eva Klein, Max M.")
        #expect(beteiligteLesbar(von(["An: Eva Klein"]), entwurf: false) == "An: Eva Klein")
        #expect(beteiligteLesbar(von(["Eva Klein", "Max M."]), entwurf: false) == "Eva Klein, Max M.")
    }

    @Test func farbenKommenAusDemKern() {
        let farbe = UIColor(Color(rgb: 0xC5496E))
        var (rot, gruen, blau, deckend) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
        #expect(farbe.getRed(&rot, green: &gruen, blue: &blau, alpha: &deckend))
        #expect([rot, gruen, blau, deckend].map { Int(($0 * 255).rounded()) } == [0xC5, 0x49, 0x6E, 0xFF])
    }

    @Test func ohneBeteiligte() {
        #expect(beteiligteLesbar(von([]), entwurf: true) == "Entwurf")
        #expect(beteiligteLesbar(von([]), entwurf: false) == "(unbekannt)")
    }
}

@Suite("Farbschema")
struct FarbschemaTests {
    private func wert(_ farbe: Color?, _ stil: UIUserInterfaceStyle) -> String? {
        guard let farbe else { return nil }
        var (rot, gruen, blau) = (CGFloat(0), CGFloat(0), CGFloat(0))
        UIColor(farbe).resolvedColor(with: UITraitCollection(userInterfaceStyle: stil)).getRed(&rot, green: &gruen, blue: &blau, alpha: nil)
        return [rot, gruen, blau].map { String(format: "%02X", Int(($0 * 255).rounded())) }.joined()
    }

    /// Auch die zusammengesetzten Farben folgen hell und dunkel.
    @Test func bienenstockFolgtHellUndDunkel() {
        let farben = Farbschema.bienenstock.farben
        #expect(wert(farben.akzent, .light) == "875F00")
        #expect(wert(farben.akzent, .dark) == "FABE00")
        #expect(wert(farben.formgrund, .light) == "F3F1EC")
        #expect(wert(farben.formgrund, .dark) == "1E2127")
        #expect(wert(farben.formzeile, .light) == "FFFFFF")
        #expect(wert(farben.formzeile, .dark) == "282C34")
        // Darauf schreibt iOS weiss — also nie helles Honig.
        #expect(wert(farben.archivieren, .light) == "875F00")
        #expect(wert(farben.archivieren, .dark) == "875F00")
    }

    /// „Standard“ überlässt iOS, was iOS bisher entschied.
    @Test func standardBleibtWieEsWar() {
        let farben = Farbschema.standard.farben
        #expect([farben.akzent, farben.grund, farben.formgrund, farben.formzeile, farben.hauptknopf, farben.zaehler, farben.verweis] == Array(repeating: nil, count: 7))
        #expect(farben.stern == .yellow)
        #expect(farben.warnung == .orange)
        #expect(farben.fehler == .red)
    }
}

@Suite("Abschottung")
struct AbschottungTests {
    @Test func fremdesErkannt() {
        #expect(Abschottung.hatFremdes(#"<img src="https://tracker.example/p.gif">"#))
        #expect(Abschottung.hatFremdes(#"<td style="background:url('http://x.example/a.png')">"#))
        #expect(!Abschottung.hatFremdes(#"<a href="https://example.org">Link</a> https://example.org"#))
    }

    @Test func ohneZustimmungBleibtFremdesFremd() {
        let html = Abschottung.vorbereiten(#"<html><head></head><body><img src="https://x.example/a.png"><img src="cid:bild1@x"></body></html>"#, fremdeErlaubt: false)
        #expect(html.contains(#"src="https://x.example/a.png""#))
        #expect(html.contains(#"src="rm-cid:bild1%40x""#))
        #expect(html.contains("img-src data: rm-cid:;"))
        #expect(html.contains("script-src 'none'"))
    }

    @Test func mitZustimmungUeberDenKern() {
        let html = Abschottung.vorbereiten(#"<body><img src="https://x.example/a.png?a=1&amp;b=2"></body>"#, fremdeErlaubt: true)
        #expect(html.hasPrefix("<head><meta http-equiv=\"Content-Security-Policy\""))
        #expect(html.contains(#"src="rm-fremd:https%3A%2F%2Fx%2Eexample%2Fa%2Epng%3Fa%3D1%26b%3D2""#))
        let adresse = URL(string: "rm-fremd:" + "https://x.example/a.png?a=1&b=2".addingPercentEncoding(withAllowedCharacters: .alphanumerics)!)!
        #expect(Abschottung.deuten(adresse, fremdeErlaubt: true) == .fremd(adresse: "https://x.example/a.png?a=1&b=2"))
        #expect(Abschottung.deuten(adresse, fremdeErlaubt: false) == .abgelehnt)
    }

    @Test func textAdressenBleiben() {
        let html = Abschottung.vorbereiten("<p>Siehe https://example.org/a</p>", fremdeErlaubt: true)
        #expect(html.contains("<p>Siehe https://example.org/a</p>"))
    }

    @Test func srcsetUmgeschrieben() {
        let html = Abschottung.vorbereiten(#"<img srcset="https://x.example/a.png 1x, https://x.example/b.png 2x">"#, fremdeErlaubt: true)
        #expect(!html.contains("https://"))
        #expect(html.contains(" 1x, rm-fremd:"))
    }

    @Test func gesperrteZiele() {
        let invalid = URL(string: "rm-fremd:" + "https://tracker.invalid/a".addingPercentEncoding(withAllowedCharacters: .alphanumerics)!)!
        #expect(Abschottung.deuten(invalid, fremdeErlaubt: true) == .abgelehnt)
        let datei = URL(string: "rm-fremd:" + "file:///etc/passwd".addingPercentEncoding(withAllowedCharacters: .alphanumerics)!)!
        #expect(Abschottung.deuten(datei, fremdeErlaubt: true) == .abgelehnt)
        #expect(Abschottung.deuten(URL(string: "https://x.example/a.png")!, fremdeErlaubt: true) == .abgelehnt)
        #expect(Abschottung.deuten(URL(string: "rm-cid:bild1%40x")!, fremdeErlaubt: false) == .inline(contentId: "bild1@x"))
    }

    @Test func nurBilder() {
        #expect(Abschottung.nurBild(AttachmentContent(fileName: "a", mediaType: "text/html", content: Data())) == nil)
        #expect(Abschottung.nurBild(AttachmentContent(fileName: "a", mediaType: "image/png", content: Data([1]))) != nil)
    }

    /// Ein `>` in einem Attributwert beendet die Marke nicht: Wer den `<head>`
    /// der Mail mit einem Muster sucht, setzt die CSP in den Wert. Unser Kopf
    /// steht deshalb vor allem aus der Mail, davor höchstens ihr Doctype.
    @Test func dieMailSchiebtDieRichtlinieNichtAusDemKopf() throws {
        let erwartet = try NSRegularExpression(
            pattern: #"(?i)^(?:<!doctype[^>]*>)?<head><meta http-equiv="Content-Security-Policy" content="[^"]*">"#
        )
        let mails = [
            #"<head title=">"><body><img src="https://tracker.example/p.gif"></body>"#,
            #"<html><head title='>'><title>x</title></head><body>a</body></html>"#,
            #"<!DOCTYPE html><html lang="de"><head data-x="<head>"><body>b</body></html>"#,
            "<!doctype html>\n<HEAD\ttitle='>'>c",
            // Ein vertikaler Tab ist für HTML Text, kein Leerraum: Der Doctype zählt dann nicht.
            "\u{0B}<!DOCTYPE html><head title='>'>d",
        ]
        for mail in mails {
            let dokument = Abschottung.vorbereiten(mail, fremdeErlaubt: false)
            let ganz = NSRange(location: 0, length: (dokument as NSString).length)
            #expect(erwartet.firstMatch(in: dokument, range: ganz) != nil, "\(dokument)")
        }
        let mitDoctype = Abschottung.vorbereiten(#"<!DOCTYPE html><html><head title=">"></head><body>e</body></html>"#, fremdeErlaubt: false)
        #expect(mitDoctype.hasPrefix("<!DOCTYPE html><head><meta http-equiv="))
        #expect(Abschottung.vorbereiten("\u{0B}<!DOCTYPE html><p>f</p>", fremdeErlaubt: false).hasPrefix("<head><meta http-equiv="))
    }

    @Test func regellisteIstJson() throws {
        let liste = try JSONSerialization.jsonObject(with: Data(Abschottung.regelliste.utf8)) as? [[String: Any]]
        #expect(liste?.count == 6)
    }
}
