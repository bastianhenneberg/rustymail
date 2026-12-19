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
        #expect(blatt.gemessen(300.2))
        #expect(blatt.hoehe == 301)
        #expect(!blatt.gemessen(200))
        #expect(blatt.gemessen(900))
        #expect(blatt.hoehe == 900)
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
        for hoehe in [550, 600, 700, 720] as [CGFloat] { #expect(blatt.gemessen(hoehe)) }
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
        #expect(await bilder.holen("n1", .inline(contentId: "logo@x"))?.inhalt == Data([1, 2, 3]))
        #expect(await bilder.holen("n1", .abgelehnt) == nil)
        await attrappe.aendern { $0.fehler["inlineBild:weg"] = .NichtGefunden(was: "weg") }
        #expect(await bilder.holen("n1", .inline(contentId: "weg")) == nil)
    }
}
