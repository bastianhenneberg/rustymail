import XCTest

/// "Alle · Privat · Geschäftlich" above the accounts (#12120): with a private
/// account only, then with a business one as well, and after a restart.
/// Against GreenMail for two users that have a mail each, IMAPS on 21993 and
/// SMTPS on 21465. RUSTYMAIL_TEST_PASSWORT names the private one; the business
/// one is the same address with "work-" in front.
final class AreaSwitchTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Switch() throws {
        XCUIDevice.shared.appearance = .light
        let home = try testpasswort()
        let work = "work-" + home
        let app = frischStarten()
        addAccount(home, business: false, app)
        warten(app.buttons["einstellungen"], 90, "Das Postfach")

        openSheet(app)
        choose("Geschäftlich", app)
        warten(app.staticTexts["Kein Konto in diesem Bereich."].firstMatch, 10, "Der Hinweis")
        bild("01-kein-konto", app)
        choose("Alle", app)
        app.buttons["Konto hinzufügen"].tap()
        addAccount(work, business: true, app)
        warten(app.buttons["einstellungen"], 90, "Das Postfach mit zwei Konten")

        for (area, name) in [("Alle", "alle"), ("Privat", "privat"), ("Geschäftlich", "geschaeftlich")] {
            openSheet(app)
            choose(area, app)
            XCTAssertEqual(app.buttons["sync-\(home)"].exists, area != "Geschäftlich", "\(home) bei \(area)")
            XCTAssertEqual(app.buttons["sync-\(work)"].exists, area != "Privat", "\(work) bei \(area)")
            bild("02-\(name)", app)
            XCUIDevice.shared.appearance = .dark
            sleep(1)
            bild("02-\(name)-dunkel", app)
            XCUIDevice.shared.appearance = .light
            app.buttons["Fertig"].tap()
            bild("03-liste-\(name)", app)
        }

        app.terminate()
        app.launchArguments = []
        app.launch()
        warten(app.buttons["einstellungen"], 60, "Das Postfach nach dem Neustart")
        openSheet(app)
        XCTAssertTrue(app.segmentedControls["areaSwitch"].buttons["Geschäftlich"].isSelected, "Die Wahl ist weg")
        XCTAssertFalse(app.buttons["sync-\(home)"].exists)
        bild("04-nach-neustart", app)
    }

    @MainActor
    private func addAccount(_ address: String, business: Bool, _ app: XCUIApplication) {
        warten(app.buttons["area"], 30, "Der Bereich in der Einrichtung")
        if business {
            app.buttons["area"].tap()
            let entry = app.buttons["Geschäftlich"]
            warten(entry, 10, "„Geschäftlich“ in der Auswahl")
            entry.tap()
        }
        // GreenMail takes the address as the password.
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address, imapPort: "21993", smtpPort: "21465"), passwort: address)
        anlegen(app)
    }

    @MainActor
    private func openSheet(_ app: XCUIApplication) {
        app.buttons["ordnerWahl"].tap()
        warten(app.segmentedControls["areaSwitch"], 10, "Der Umschalter")
    }

    @MainActor
    private func choose(_ area: String, _ app: XCUIApplication) {
        let button = app.segmentedControls["areaSwitch"].buttons[area]
        button.tap()
        sleep(1)
        XCTAssertTrue(button.isSelected, "„\(area)“ ist nicht gewählt")
        XCTAssertTrue(app.buttons["Fertig"].exists, "Das Blatt ging zu")
    }
}
