import XCTest

/// Der Bau ohne `test-support` vertraut dem GreenMail nicht: Sein Zertifikat
/// stammt von keiner Stelle, die das Gerät kennt. Die Einrichtung muss an der
/// Zertifikatsprüfung scheitern — sonst prüft die App Zertifikate nicht.
///
/// Auf Desktop und Android heisst der Grund `UnknownIssuer`. Unter iOS prüft
/// der Plattform-Prüfer über das Security-Framework, und der meldet
/// `errSecNotTrusted` (-67843) — dieselbe Ablehnung, anderer Name.
final class Freigabe: XCTestCase {
    @MainActor
    func testFreigabeLehntGreenmailAb() throws {
        let passwort = try testpasswort()
        let app = frischStarten()
        greenmailEintragen(app, passwort: passwort)
        app.buttons["anlegen"].tap()
        let meldung = app.staticTexts["einrichtenMeldung"]
        warten(meldung, 60, "Die Ablehnung")
        XCTAssertTrue(meldung.label.contains("invalid peer certificate"), "Keine Zertifikatsablehnung: \(meldung.label)")
        XCTAssertTrue(
            meldung.label.contains("UnknownIssuer") || meldung.label.contains("-67843"),
            "Abgelehnt, aber nicht als unbekannter Aussteller: \(meldung.label)"
        )
        XCTAssertFalse(app.buttons["schreiben"].exists, "Das Konto wurde trotzdem angelegt")
        bild("freigabe-abgelehnt", app)
    }
}
