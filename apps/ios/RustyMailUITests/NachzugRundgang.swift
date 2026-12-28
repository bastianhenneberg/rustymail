import XCTest

/// Was die iOS-App mit #11653 nachzieht: Absenderkreise und Namen, HTML sofort
/// im Original, das Gespräch als Stapel, das Farbschema „Bienenstock“. Die Post
/// dazu liefert `docs/nachzug_testpost.py` in den GreenMail ein.
final class NachzugRundgang: XCTestCase {
    private static let gespraech = "Terrasse am Nordhang"

    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Rundgang() throws {
        let app = try einrichten(Testkonto(adresse: "ios-nachzug@localhost", benutzer: "ios-nachzug@localhost"))
        bild("30-liste-hell", app)

        // HTML steht sofort im Original da.
        zeile("Lauf fehlgeschlagen", app).tap()
        original(app)
        bild("31-github-original", app)
        zurueck(app)
        zeile("Stauden im Winter", app).tap()
        warten(app.buttons["bilderLaden"], 30, "Der Hinweis auf gesperrte Bilder")
        original(app)
        bild("32-feste-breite", app)
        zurueck(app)

        // Der Stapel: eigene Antworten, Bündel, eingeklappter Verlauf.
        zeile(Self.gespraech, app).tap()
        warten(app.buttons["buendel"], 60, "Das Bündel — ohne eigene Antworten gibt es keines")
        original(app)
        XCTAssertTrue(app.buttons["buendel"].label.contains("4 ältere Nachrichten"), app.buttons["buendel"].label)
        XCTAssertTrue(zugeklappt("Du", app).exists, "„Du“ an der eigenen Antwort fehlt")
        // The answers below each other: the last one's button is the one used here.
        app.buttons["viewOptions"].firstMatch.tap()
        XCTAssertEqual(app.buttons["verlaufUmklappen"].label, "Verlauf zeigen")
        bild("33-stapel", app)
        app.buttons["verlaufUmklappen"].tap()
        XCTAssertEqual(app.buttons["verlaufUmklappen"].label, "Verlauf ausblenden")
        original(app)
        bild("34-verlauf-offen", app)
        app.buttons["verlaufUmklappen"].tap()
        app.buttons["signaturUmklappen"].tap()
        original(app)
        bild("35-signatur-ganz", app)
        app.buttons["buendel"].tap()
        sleep(1)
        bild("36-buendel-offen", app)

        // Die eben gesendete Antwort erscheint im offenen Gespräch.
        app.buttons["antworten"].tap()
        let text = app.textViews["text"]
        warten(text, 20, "Die Schreibmaske")
        text.tap()
        text.typeText("Vielen Dank, bis Montag.")
        app.buttons["senden"].tap()
        let antwort = zugeklappt("Vielen Dank, bis Montag.", app)
        for _ in 0..<12 where !antwort.waitForExistence(timeout: 5) { app.swipeUp() }
        warten(antwort, 5, "Die eigene Antwort im Gespräch")
        for _ in 0..<6 where !antwort.isHittable { app.swipeUp() }
        sleep(1)
        bild("37-eigene-antwort", app)
        zurueck(app)

        // Gesendet und Entwürfe nennen die Empfänger, einmal. GreenMail nennt
        // keine Rollen, dort heisst der Ordner deshalb „Sent“.
        ordner("Sent", app)
        warten(zeile("An: Lena Sommer", app), 30, "„An: Lena Sommer“")
        bild("38-gesendet", app)
        entwurfAnlegen(an: "Eva Klein <eva@klein.example>", betreff: "Rückfrage zur Rechnung", app)
        ordner("Entwürfe", app)
        let entwurf = zeile("Rückfrage zur Rechnung", app)
        warten(entwurf, 30, "Der Entwurf")
        XCTAssertTrue(entwurf.label.contains("An: Eva Klein"), entwurf.label)
        XCTAssertFalse(entwurf.label.contains("An: An:"), entwurf.label)
        bild("39-entwuerfe", app)
        ordner("Posteingang", app)
        suche("40-suche", app)

        // Dunkel, dann Bienenstock dunkel und hell.
        waehlen(["Dunkel"], "41-einstellungen-dunkel", hell: false, app)
        liste("42-liste-dunkel", hell: false, app)
        stapel("43-stapel-dunkel", app)
        waehlen(["Bienenstock"], "44-einstellungen-bienenstock-dunkel", hell: false, app)
        liste("45-liste-bienenstock-dunkel", hell: false, app)
        stapel("46-stapel-bienenstock-dunkel", app)
        waehlen(["Hell"], "47-einstellungen-bienenstock-hell", hell: true, app)
        liste("48-liste-bienenstock-hell", hell: true, app)
        stapel("49-stapel-bienenstock-hell", app)
        suche("50-suche-bienenstock-hell", app)
        app.buttons["ordnerWahl"].tap()
        warten(app.buttons["ordner-Sent"], 10, "Die Ordner")
        sleep(1)
        bild("51-ordner-bienenstock-hell", app)
        app.buttons["ordner-Posteingang"].tap()
        app.buttons["schreiben"].tap()
        warten(app.textViews["text"], 20, "Die Schreibmaske")
        app.textViews["text"].tap()
        sleep(1)
        bild("52-schreiben-bienenstock-hell", app)
    }

    /// Auf dem schmalsten Telefon, das iOS 18 noch hat (iPhone SE, 375 Punkte).
    @MainActor
    func test2Schmal() throws {
        let app = try einrichten(Testkonto(adresse: "ios-schmal@localhost", benutzer: "ios-schmal@localhost"))
        bild("60-schmal-liste", app)
        zeile("Lauf fehlgeschlagen", app).tap()
        original(app)
        bild("61-schmal-github", app)
        zurueck(app)
        stapel("62-schmal-stapel", app)
    }

    /// Was beim Wechsel verdeckt ist, zieht trotzdem um: die Liste unter den
    /// Einstellungen, und die Einstellungen unter dem Konto, wenn das System wechselt.
    @MainActor
    func test3Farbwechsel() throws {
        continueAfterFailure = true
        XCUIDevice.shared.appearance = .light
        defer { XCUIDevice.shared.appearance = .light }
        let app = try einrichten(Testkonto(adresse: "ios-schmal@localhost", benutzer: "ios-schmal@localhost"))
        waehlen(["Bienenstock", "Dunkel"], "70-einstellungen-dunkel", hell: false, app)
        liste("71-liste-dunkel", hell: false, app)
        waehlen(["Hell"], "72-einstellungen-hell", hell: true, app)
        liste("73-liste-hell", hell: true, app)
        waehlen(["Wie das System"], "74-einstellungen-system", hell: true, app)

        app.buttons["einstellungen"].tap()
        let konto = app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS 'ios-schmal@localhost'")).firstMatch
        warten(konto, 10, "Das Konto in den Einstellungen")
        konto.tap()
        warten(app.descendants(matching: .any)["schreibweise"].firstMatch, 10, "Die Seite des Kontos")
        XCUIDevice.shared.appearance = .dark
        sleep(2)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(konto, 10, "Die Einstellungen")
        sleep(1)
        bild("75-einstellungen-system-dunkel", app)
        grund(konto, hell: false, "Einstellungen nach dem Wechsel des Systems")
        zurueck(app)
        liste("76-liste-system-dunkel", hell: false, app)
    }

    /// Entwürfe von anderen Geräten stehen gleich nach dem Öffnen da, nicht erst
    /// mit dem Takt der Beobachtung nach bis zu 60 s (#1932).
    @MainActor
    func test4Entwuerfe() throws {
        let app = try einrichten(Testkonto(adresse: "ios-entwuerfe@localhost", benutzer: "ios-entwuerfe@localhost"))
        ordner("Entwürfe", app)
        let beginn = Date()
        warten(zeile("Rückfrage zur Rechnung", app), 15, "Der Entwurf vom anderen Gerät")
        XCTContext.runActivity(named: "Entwurf da nach \(Date().timeIntervalSince(beginn)) s") { _ in }
        bild("80-entwuerfe-sofort", app)
    }

    // MARK: Helfer

    @MainActor
    private func einrichten(_ konto: Testkonto) throws -> XCUIApplication {
        _ = try testpasswort()
        let app = frischStarten()
        // GreenMail nimmt für ein selbst angelegtes Konto die Adresse als Passwort.
        greenmailEintragen(app, konto: konto, passwort: konto.adresse)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(zeile("Lauf fehlgeschlagen", app), 60, "Die Testpost")
        // Ein Name statt der Adresse.
        warten(zeile("Lena Sommer", app), 30, "Der Name in der Liste")
        sleep(2)
        return app
    }

    @MainActor
    private func zeile(_ teil: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", teil)).firstMatch
    }

    @MainActor
    private func zugeklappt(_ teil: String, _ app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "identifier == 'zugeklappt' AND label CONTAINS %@", teil)).firstMatch
    }

    /// Wartet auf das Original und darauf, dass es seine Höhe hat.
    @MainActor
    private func original(_ app: XCUIApplication) {
        let blatt = app.webViews.firstMatch
        warten(blatt, 30, "Das Original")
        sleep(1) // Ein altes Blatt ist dann fort, das neue gebaut.
        // Ungemessen ist es einen Punkt hoch, eine Zeile Text gut fünfzig. Unter
        // XCUITest braucht WebKit rund drei Sekunden, sonst knapp eine.
        for _ in 0..<40 where !(blatt.exists && blatt.frame.height > 20) { Thread.sleep(forTimeInterval: 0.25) }
        XCTAssertGreaterThan(blatt.frame.height, 20, "Das Blatt bleibt leer")
        sleep(1)
    }

    @MainActor
    private func zurueck(_ app: XCUIApplication) {
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["schreiben"], 10, "Das Postfach")
    }

    @MainActor
    private func liste(_ name: String, hell: Bool, _ app: XCUIApplication) {
        let erste = zeile("Lauf fehlgeschlagen", app)
        warten(erste, 10, "Die Liste")
        sleep(1)
        bild(name, app)
        grund(erste, hell: hell, name)
    }

    /// Ob das Element auf hellem oder dunklem Grund steht, am Bild gemessen:
    /// Schrift und Kreis wiegen gegen die Fläche wenig.
    @MainActor
    private func grund(_ element: XCUIElement, hell: Bool, _ wo: String) {
        guard let bild = element.screenshot().image.cgImage else { return XCTFail("\(wo): kein Bild") }
        var grau: UInt8 = 0
        let flaeche = CGContext(
            data: &grau, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 1,
            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue
        )
        flaeche?.interpolationQuality = .high
        flaeche?.draw(bild, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        if hell {
            XCTAssertGreaterThan(grau, 170, "\(wo): dunkler Grund in heller Darstellung")
        } else {
            XCTAssertLessThan(grau, 110, "\(wo): heller Grund in dunkler Darstellung")
        }
    }

    @MainActor
    private func stapel(_ name: String, _ app: XCUIApplication) {
        zeile(Self.gespraech, app).tap()
        warten(app.buttons["buendel"], 60, "Das Bündel")
        original(app)
        bild(name, app)
        zurueck(app)
    }

    @MainActor
    private func ordner(_ name: String, _ app: XCUIApplication) {
        app.buttons["ordnerWahl"].tap()
        let wahl = app.buttons["ordner-\(name)"]
        warten(wahl, 10, "Der Ordner \(name)")
        sleep(1) // Ein Blatt, das noch einfährt, schluckt den Tipp.
        wahl.tap()
        warten(app.navigationBars[name], 20, "\(name) als Titel")
    }

    @MainActor
    private func suche(_ name: String, _ app: XCUIApplication) {
        app.buttons["suchen"].tap()
        let feld = app.searchFields.firstMatch
        warten(feld, 10, "Das Suchfeld")
        feld.tap()
        feld.typeText("Terrasse")
        warten(app.buttons["serverSuche"], 20, "Das Ergebnis")
        sleep(1)
        bild(name, app)
        for _ in 0..<3 where !app.buttons["schreiben"].waitForExistence(timeout: 2) {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }
    }

    @MainActor
    private func waehlen(_ namen: [String], _ name: String, hell: Bool, _ app: XCUIApplication) {
        app.buttons["einstellungen"].tap()
        for wahl in namen {
            warten(app.buttons[wahl], 10, "Die Wahl „\(wahl)“")
            app.buttons[wahl].tap()
        }
        sleep(1)
        bild(name, app)
        for zeile in ["Wie das System", "Bienenstock"] {
            grund(app.buttons[zeile], hell: hell, "\(name), „\(zeile)“")
        }
        zurueck(app)
    }
}
