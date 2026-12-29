import XCTest

/// The area of an account is asked while setting it up, with "Privat" chosen,
/// and can be changed in its settings; both survive a restart (#12062).
/// Against GreenMail for a user that has a mail, IMAPS on 21993 and SMTPS on 21465.
final class AreaTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1SetupAndSettings() throws {
        XCUIDevice.shared.appearance = .light
        // GreenMail takes the address as the password.
        let address = try testpasswort()
        let app = frischStarten()
        warten(app.buttons["area"], 30, "Der Bereich in der Einrichtung")
        expect("Privat", app)
        bild("01-einrichten-privat", app)
        choose("Geschäftlich", app)
        bild("02-einrichten-geschaeftlich", app)
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address, imapPort: "21993", smtpPort: "21465"), passwort: address)
        anlegen(app)
        warten(app.buttons["einstellungen"], 90, "Das Postfach")

        restart(app)
        openAccount(address, app)
        expect("Geschäftlich", app)
        bild("03-einstellungen-geschaeftlich", app)

        choose("Privat", app)
        app.buttons["Speichern"].tap()
        XCTAssertTrue(app.buttons["area"].waitForNonExistence(timeout: 60), "Das Konto bleibt offen")
        restart(app)
        openAccount(address, app)
        expect("Privat", app)
        bild("04-einstellungen-privat-nach-neustart", app)
    }

    @MainActor
    private func expect(_ area: String, _ app: XCUIApplication) {
        let field = app.buttons["area"]
        let shown = "\(field.label) \(field.value as? String ?? "")"
        XCTAssertTrue(shown.contains(area), "Der Bereich zeigt „\(shown)“, nicht „\(area)“")
    }

    @MainActor
    private func choose(_ area: String, _ app: XCUIApplication) {
        app.buttons["area"].tap()
        let entry = app.buttons[area]
        warten(entry, 10, "„\(area)“ in der Auswahl")
        entry.tap()
        sleep(1)
        expect(area, app)
    }

    @MainActor
    private func restart(_ app: XCUIApplication) {
        app.terminate()
        app.launchArguments = []
        app.launch()
        warten(app.buttons["einstellungen"], 60, "Das Postfach nach dem Neustart")
    }

    @MainActor
    private func openAccount(_ address: String, _ app: XCUIApplication) {
        app.buttons["einstellungen"].tap()
        let account = app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", address)).firstMatch
        warten(account, 10, "Das Konto")
        account.tap()
        warten(app.buttons["area"], 15, "Der Bereich in den Einstellungen")
        sleep(1)
    }
}
