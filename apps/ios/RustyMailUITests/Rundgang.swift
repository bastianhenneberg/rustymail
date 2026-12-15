import XCTest

/// Der Rundgang gegen den GreenMail-Testserver, durch alles, was die erste
/// Runde kann: einrichten, Liste, lesen, Original, schreiben, suchen (auch
/// beim Server), wischen und zurücknehmen, dunkel. Jeder Schritt legt ein Bild ab.
///
/// Läuft nur im Testbau (`build.sh --testserver`): Nur der vertraut dem
/// selbstsignierten Zertifikat des GreenMail.
final class Rundgang: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func testRundgang() throws {
        let passwort = try testpasswort()
        let app = frischStarten()

        // 1 — Einrichten
        greenmailEintragen(app, passwort: passwort)
        bild("01-einrichten", app)
        app.buttons["anlegen"].tap()

        // 2 — Liste
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        let willkommen = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "Willkommen")).firstMatch
        warten(willkommen, 60, "Die Testpost „Willkommen“")
        bild("02-liste", app)

        // 3 — Lesen, mit dem Original einer HTML-Mail
        let html = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "Newsletter")).firstMatch
        warten(html, 30, "Die HTML-Testpost")
        html.tap()
        warten(app.buttons["originalOeffnen"], 30, "Der Knopf „Original“")
        bild("03-lesen", app)
        app.buttons["originalOeffnen"].tap()
        warten(app.buttons["bilderLaden"], 30, "Der Hinweis auf gesperrte fremde Bilder")
        warten(app.webViews["original"], 30, "Das Original")
        sleep(2)
        bild("04-original", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()

        // 4 — Schreiben und senden
        warten(app.buttons["schreiben"], 10, "Das Postfach")
        app.buttons["schreiben"].tap()
        warten(app.textFields["an"], 20, "Die Schreibmaske")
        eintippen(app.textFields["an"], "original@localhost", app)
        eintippen(app.textFields["betreffFeld"], "Rundgang vom iPhone", app)
        let text = app.textViews["text"]
        text.tap()
        text.typeText("Gesendet aus dem Simulator.")
        // Kein Zeichen verloren: Das Feld zeigt, was getippt wurde.
        XCTAssertEqual((text.value as? String)?.hasPrefix("Gesendet aus dem Simulator."), true, "Getippt: \(text.value ?? "")")
        bild("05-schreiben", app)
        app.buttons["senden"].tap()
        let quittung = app.staticTexts["leistenText"]
        warten(quittung, 60, "Die Quittung")
        XCTAssertEqual(quittung.label, "Gesendet.")

        // 5 — Suchen, erst hier, dann beim Server
        app.buttons["suchen"].tap()
        let feld = app.searchFields.firstMatch
        warten(feld, 10, "Das Suchfeld")
        feld.tap()
        feld.typeText("Rechnung")
        warten(app.buttons["serverSuche"], 20, "Der Knopf „Auch auf dem Server suchen“")
        sleep(1)
        bild("06-suche", app)
        app.buttons["serverSuche"].tap()
        warten(app.staticTexts["Auf dem Server gesucht."], 60, "Das Ergebnis vom Server")
        bild("07-suche-server", app)
        // Mit offenem Suchfeld steht oben nur dessen Schließen-Knopf; erst
        // danach erscheint „Zurück“. Also so oft oben links, bis die Liste da ist.
        for _ in 0..<3 where !willkommen.waitForExistence(timeout: 2) {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }

        // 6 — Wischen und zurücknehmen
        warten(willkommen, 20, "Die Liste")
        willkommen.swipeRight()
        if app.buttons["Archivieren"].waitForExistence(timeout: 3) { app.buttons["Archivieren"].tap() }
        warten(app.buttons["rueckgaengig"], 20, "„Rückgängig“ in der Leiste")
        XCTAssertFalse(willkommen.exists, "Archiviertes steht noch in der Liste")
        bild("08-gewischt", app)
        app.buttons["rueckgaengig"].tap()
        warten(willkommen, 60, "Das zurückgenommene Gespräch")
        bild("09-zurueck", app)

        // 7 — Dunkel
        app.buttons["einstellungen"].tap()
        let dunkel = app.buttons["Dunkel"]
        warten(dunkel, 10, "Die Wahl „Dunkel“")
        dunkel.tap()
        bild("10-einstellungen-dunkel", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(willkommen, 10, "Die Liste")
        bild("11-liste-dunkel", app)
        html.tap()
        warten(app.buttons["originalOeffnen"], 30, "Das Gespräch")
        bild("12-lesen-dunkel", app)
    }
}
