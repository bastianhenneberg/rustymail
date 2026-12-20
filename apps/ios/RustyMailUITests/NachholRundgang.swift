import XCTest

/// Ältere Mails nachholen (#11675) gegen GreenMail. Die Post dazu liefert
/// `docs/nachholen_testpost.py`: 650 Mails, auf dem Gerät davon die neuesten
/// 200. Dazwischen steht `docs/nachholen_vermittler.py`.
final class NachholRundgang: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// „Neueste zuerst“: Ladezeile, Fehler, offline und weiter bis zur ältesten.
    @MainActor
    func test1BisZurAeltesten() throws {
        defer { XCUIDevice.shared.appearance = .light }
        let app = try einrichten()
        try vermittler("halten")
        wischenBis(app.staticTexts["Ältere Mails werden geholt …"], app)
        try hellUndDunkel("120-ladezeile", app)

        try vermittler("nein")
        warten(text("Nicht geholt", app), 20, "Der Fehler")
        try hellUndDunkel("121-fehler", app)

        try vermittler("weg")
        app.buttons["nachholen"].tap()
        warten(text("Offline.", app), 40, "Der Hinweis offline")
        try hellUndDunkel("122-offline", app)

        // Zum zweiten Mal dieselbe Zeile: Dreht sich das Rad wieder?
        try vermittler("durch")
        try vermittler("halten")
        // Nicht nötig, wenn ein Abgleich den Server schon wieder erreicht hat.
        if app.buttons["nachholen"].exists { app.buttons["nachholen"].tap() }
        warten(app.staticTexts["Ältere Mails werden geholt …"], 20, "Die Ladezeile")
        try aufnehmen("123-ladezeile-wieder-hell", app)
        try vermittler("durch")

        wischenBis(nummer("001", app), app)
        wischenBis(app.staticTexts["Keine älteren Mails in diesem Ordner."], app)
        try hellUndDunkel("124-ende", app)
        XCTAssertFalse(app.buttons["nachholen"].exists)
    }

    /// Ohne Halt vom Anfang bis zur ältesten, so schnell es geht.
    @MainActor
    func test2SchnellesWischen() throws {
        let app = try einrichten()
        wischenBis(nummer("001", app), app)
        warten(app.staticTexts["Keine älteren Mails in diesem Ordner."], 10, "Das Ende")
    }

    /// Anders sortiert oder gefiltert holt nur der Knopf.
    @MainActor
    func test3KnopfUeberDerListe() throws {
        defer { XCUIDevice.shared.appearance = .light }
        let app = try einrichten()
        waehlen("Ungelesen", app)
        warten(app.buttons["nachholen"], 10, "Der Knopf beim Filter")
        try hellUndDunkel("130-filter", app)
        waehlen("Mit Anhang", app)
        erste("Nummer 650", app)
        warten(app.buttons["filterChip"], 5, "Der Chip")
        XCTAssertTrue(nummer("600", app).exists && !nummer("649", app).exists, "Nur Mails mit Anhang")
        try hellUndDunkel("135-mit-anhang", app)
        app.buttons["filterChip"].tap()
        waehlen("Älteste zuerst", app)
        erste("Nummer 451", app)
        try hellUndDunkel("131-aelteste-zuerst", app)
        try vermittler("halten")
        app.buttons["nachholen"].tap()
        warten(app.staticTexts["Ältere Mails werden geholt …"], 10, "Die Ladezeile")
        try hellUndDunkel("132-aelteste-laedt", app)
        try vermittler("nein")
        warten(text("Nicht geholt", app), 20, "Der Fehler")
        try hellUndDunkel("133-aelteste-fehler", app)
        try vermittler("durch")
        for unten in ["Nummer 251", "Nummer 051", "Nummer 001"] {
            app.buttons["nachholen"].tap()
            erste(unten, app)
        }
        XCTAssertTrue(app.buttons["nachholen"].waitForNonExistence(timeout: 5), "Der Ordner ist vollständig")
        try hellUndDunkel("134-aelteste-fertig", app)
    }

    /// Grosse Schrift; `RUSTYMAIL_GERAET` sagt, auf welchem Gerät.
    @MainActor
    func test4GrosseSchrift() throws {
        let app = try einrichten()
        app.terminate()
        app.launchArguments = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXL"]
        app.launch()
        warten(nummer("6", app), 30, "Die Liste")
        waehlen("Älteste zuerst", app)
        warten(app.buttons["nachholen"], 10, "Der Knopf")
        try aufnehmen("140-grosse-schrift-knopf", app)
        app.buttons["sortierChip"].tap()
        try vermittler("nein")
        wischenBis(text("Nicht geholt", app), app)
        try aufnehmen("141-grosse-schrift-fehler", app)
        try vermittler("durch")
    }

    // MARK: Helfer

    @MainActor
    private func einrichten() throws -> XCUIApplication {
        _ = try testpasswort()
        try vermittler("durch")
        XCUIDevice.shared.appearance = .light
        let app = frischStarten()
        let konto = Testkonto(adresse: "ios-nachholen@localhost", benutzer: "ios-nachholen@localhost", imapPort: "4993")
        greenmailEintragen(app, konto: konto, passwort: konto.adresse)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(nummer("650", app), 60, "Die Testpost")
        return app
    }

    /// Der Testlauf spricht mit dem Vermittler über localhost, wie die App.
    private func vermittler(_ wort: String) throws {
        let adresse = try XCTUnwrap(URL(string: "http://localhost:4792/\(wort)"))
        _ = try Data(contentsOf: adresse)
    }

    /// Wischt ohne Pause nach unten, bis `ziel` da ist.
    @MainActor
    private func wischenBis(_ ziel: XCUIElement, _ app: XCUIApplication) {
        var wischer = 0
        while !ziel.exists, wischer < 150 {
            app.collectionViews.firstMatch.swipeUp(velocity: XCUIGestureVelocity(6000))
            wischer += 1
        }
        XCTAssertTrue(ziel.waitForExistence(timeout: 10), "Nach \(wischer) Wischern nicht da: \(ziel)")
        print("NACHHOLEN: \(wischer) Wischer")
    }

    @MainActor
    private func text(_ anfang: String, _ app: XCUIApplication) -> XCUIElement {
        app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH %@", anfang)).firstMatch
    }

    @MainActor
    private func nummer(_ nummer: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", "Nummer \(nummer)")).firstMatch
    }

    /// Wartet, bis die oberste Zeile `teil` nennt.
    @MainActor
    private func erste(_ teil: String, _ app: XCUIApplication) {
        let oben = nummer("", app)
        let erwartung = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS %@", teil), object: oben)
        XCTAssertEqual(XCTWaiter.wait(for: [erwartung], timeout: 20), .completed, "Oben steht nicht \(teil), sondern \(oben.label)")
    }

    @MainActor
    private func waehlen(_ name: String, _ app: XCUIApplication) {
        app.buttons["listenmenue"].tap()
        warten(app.buttons["Ungelesen"], 10, "Das Menü")
        // Bei grosser Schrift ist es auf dem iPhone SE höher als sein Fenster.
        for _ in 0..<3 where !(app.buttons[name].exists && app.buttons[name].isHittable) {
            app.buttons["Ungelesen"].swipeUp(velocity: .slow)
        }
        warten(app.buttons[name], 10, "„\(name)“ im Menü")
        sleep(1) // Ein Menü, das noch aufgeht, schluckt den Tipp.
        app.buttons[name].tap()
        sleep(1)
    }

    @MainActor
    private func hellUndDunkel(_ name: String, _ app: XCUIApplication) throws {
        try aufnehmen(name + "-hell", app)
        XCUIDevice.shared.appearance = .dark
        try aufnehmen(name + "-dunkel", app)
        XCUIDevice.shared.appearance = .light
    }

    /// Das Bild macht der Vermittler mit `simctl io`, mitsamt der Statusleiste.
    @MainActor
    private func aufnehmen(_ name: String, _ app: XCUIApplication) throws {
        sleep(2)
        bild(name, app)
        try vermittler("bild/\(name)")
    }
}
