import XCTest

/// Filtern und sortieren (#11672) gegen GreenMail. Die Post dazu liefert
/// `docs/sortierung_testpost.py`: 240 Mails, auf dem Gerät davon die neuesten 200.
final class SortierRundgang: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Rundgang() throws {
        XCUIDevice.shared.appearance = .light
        defer { XCUIDevice.shared.appearance = .light }
        let app = try einrichten()
        XCTAssertFalse(app.buttons["filterChip"].exists || app.buttons["sortierChip"].exists, "Ein Chip in der Vorgabe")
        menueBild("90-menue-hell", app)
        waehlen("Ungelesen", app)
        erste("Auftrag 234", app)
        aufnehmen("91-filter-hell", app)
        waehlen("Absender A–Z", app)
        erste("Anna Albers", app)
        aufnehmen("92-filter-und-absender-hell", app)
        menueBild("93-menue-gewaehlt-hell", app)

        // Die Suche findet auch Gelesenes: Sie läuft an beidem vorbei.
        app.buttons["suchen"].tap()
        warten(app.searchFields.firstMatch, 10, "Das Suchfeld")
        app.searchFields.firstMatch.tap()
        app.searchFields.firstMatch.typeText("Auftrag 239")
        warten(app.buttons.containing(NSPredicate(format: "label CONTAINS 'Auftrag 239'")).firstMatch, 20, "Der gelesene Treffer")
        for _ in 0..<3 where !app.buttons["schreiben"].waitForExistence(timeout: 2) {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }

        // Das X am Filter lässt die Sortierung stehen; Älteste zuerst blättert bis ans Ende.
        app.buttons["filterChip"].tap()
        XCTAssertTrue(app.buttons["filterChip"].waitForNonExistence(timeout: 5), "Der Filter-Chip bleibt")
        XCTAssertTrue(app.buttons["sortierChip"].exists, "Der Sortier-Chip ist mit weg")
        waehlen("Älteste zuerst", app)
        erste("Auftrag 41", app)
        aufnehmen("94-aelteste-hell", app)
        for _ in 0..<60 where !auftrag("Auftrag 240", app).exists { app.swipeUp(velocity: .fast) }
        warten(auftrag("Auftrag 240", app), 5, "Das Ende der Liste")
        aufnehmen("95-aelteste-am-ende-hell", app)

        // Der Filter endet beim Ordnerwechsel, die Sortierung gehört dem Ordner.
        waehlen("Markiert", app)
        erste("Auftrag 62", app)
        ordner("Projekte", app)
        erste("Auftrag 303", app)
        XCTAssertFalse(app.buttons["filterChip"].exists || app.buttons["sortierChip"].exists, "Die Wahl ging mit")
        waehlen("Ungelesen", app)
        warten(app.staticTexts["Keine ungelesenen Mails in Projekte"], 10, "Das leere Ergebnis")
        aufnehmen("96-leer-hell", app)
        ordner("Posteingang", app)
        erste("Auftrag 41", app)
        XCTAssertFalse(app.buttons["filterChip"].exists, "Der Filter überlebt den Ordnerwechsel")

        // Gemerkt über den Neustart, und das X setzt den Ordner zurück.
        neuStarten(app)
        erste("Auftrag 41", app)
        XCUIDevice.shared.appearance = .dark
        aufnehmen("97-aelteste-dunkel", app)
        waehlen("Ungelesen", app)
        erste("Auftrag 45", app)
        aufnehmen("98-filter-und-aelteste-dunkel", app)
        menueBild("99-menue-dunkel", app)
        app.buttons["sortierChip"].tap()
        erste("Auftrag 234", app)
        XCTAssertFalse(app.buttons["sortierChip"].exists, "Der Sortier-Chip bleibt")
        aufnehmen("100-filter-dunkel", app)
        ordner("Projekte", app)
        waehlen("Markiert", app)
        warten(app.staticTexts["Keine markierten Mails in Projekte"], 10, "Das leere Ergebnis")
        aufnehmen("101-leer-dunkel", app)
        neuStarten(app)
        erste("Auftrag 240", app)
        XCTAssertFalse(app.buttons["sortierChip"].exists, "Das X wurde nicht gemerkt")

        // Dasselbe im Farbschema „Bienenstock“.
        app.buttons["einstellungen"].tap()
        warten(app.buttons["Bienenstock"], 10, "Das Farbschema")
        app.buttons["Bienenstock"].tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        waehlen("Ungelesen", app)
        waehlen("Älteste zuerst", app)
        erste("Auftrag 45", app)
        aufnehmen("102-bienenstock-dunkel", app)
        XCUIDevice.shared.appearance = .light
        aufnehmen("103-bienenstock-hell", app)
        app.buttons["sortierChip"].tap()
        erste("Auftrag 234", app)
    }

    /// Schmales Telefon und grosse Schrift; `RUSTYMAIL_GERAET` sagt, auf welchem Gerät.
    @MainActor
    func test2SchmalUndGross() throws {
        let app = try einrichten()
        menueBild("110-menue", app)
        waehlen("Ungelesen", app)
        waehlen("Älteste zuerst", app)
        erste("Auftrag 45", app)
        aufnehmen("111-beide-chips", app)
        neuStarten(app, schrift: "UICTContentSizeCategoryAccessibilityXL")
        waehlen("Ungelesen", app)
        erste("Auftrag 45", app)
        aufnehmen("112-grosse-schrift-chips", app)
        menueBild("113-grosse-schrift-menue", app)
        ordner("Projekte", app)
        waehlen("Ungelesen", app)
        warten(app.staticTexts["Keine ungelesenen Mails in Projekte"], 10, "Das leere Ergebnis")
        aufnehmen("114-grosse-schrift-leer", app)
    }

    // MARK: Helfer

    @MainActor
    private func einrichten() throws -> XCUIApplication {
        _ = try testpasswort()
        let app = frischStarten()
        let konto = Testkonto(adresse: "ios-sortierung@localhost", benutzer: "ios-sortierung@localhost")
        greenmailEintragen(app, konto: konto, passwort: konto.adresse)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(auftrag("Auftrag 240", app), 60, "Die Testpost")
        return app
    }

    /// Noch einmal, mit dem Bestand von eben.
    @MainActor
    private func neuStarten(_ app: XCUIApplication, schrift: String? = nil) {
        app.terminate()
        app.launchArguments = schrift.map { ["-UIPreferredContentSizeCategoryName", $0] } ?? []
        app.launch()
        warten(app.buttons["schreiben"], 30, "Das Postfach")
        warten(auftrag("Auftrag", app), 30, "Die Liste")
    }

    @MainActor
    private func auftrag(_ teil: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", teil)).firstMatch
    }

    /// Wartet, bis die oberste Zeile `teil` nennt.
    @MainActor
    private func erste(_ teil: String, _ app: XCUIApplication) {
        let oben = auftrag("Auftrag", app)
        let erwartung = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", teil), object: oben)
        XCTAssertEqual(XCTWaiter.wait(for: [erwartung], timeout: 15), .completed, "Oben steht nicht \(teil), sondern \(oben.label)")
    }

    @MainActor
    private func waehlen(_ name: String, _ app: XCUIApplication) {
        app.buttons["listenmenue"].tap()
        warten(app.buttons[name], 10, "„\(name)“ im Menü")
        sleep(1) // Ein Menü, das noch aufgeht, schluckt den Tipp.
        app.buttons[name].tap()
        sleep(1)
    }

    @MainActor
    private func menueBild(_ name: String, _ app: XCUIApplication) {
        app.buttons["listenmenue"].tap()
        warten(app.buttons["Markiert"], 10, "Das Menü")
        warten(app.staticTexts["Sortieren (dieser Ordner)"], 5, "Die Überschrift im Menü")
        aufnehmen(name, app)
        // Daneben getippt geht es zu.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.9)).tap()
        XCTAssertTrue(app.buttons["Markiert"].waitForNonExistence(timeout: 5), "Das Menü bleibt offen")
    }

    @MainActor
    private func ordner(_ name: String, _ app: XCUIApplication) {
        app.buttons["ordnerWahl"].tap()
        let wahl = app.buttons["ordner-\(name)"]
        for _ in 0..<4 where !wahl.waitForExistence(timeout: 3) { app.swipeUp() }
        sleep(1) // Ein Blatt, das noch einfährt, schluckt den Tipp.
        wahl.tap()
        warten(app.navigationBars[name], 20, "\(name) als Titel")
    }

    /// Erst wenn nichts mehr einfährt.
    @MainActor
    private func aufnehmen(_ name: String, _ app: XCUIApplication) {
        sleep(3)
        bild(name, app)
    }
}
