import XCTest

/// Swiping a draft asks before it is discarded, the menu of a row deletes, and
/// the spam folder offers no "Als Spam" (#12070). Against GreenMail with the
/// mails of `docs/row_actions_testpost.py`, IMAPS on 20993 and SMTPS on 20465.
final class RowActionsTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1RowActions() throws {
        XCUIDevice.shared.appearance = .light
        let app = frischStarten()
        // GreenMail takes the address as the password.
        let address = try testpasswort()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address, imapPort: "20993", smtpPort: "20465"), passwort: address)
        anlegen(app)
        warten(cell("Angebot Dachrinne", app), 90, "Der Posteingang")
        sleep(3)

        // "Löschen" in the menu: gone, and back with "Rückgängig".
        openMenu("Angebot Dachrinne", app)
        XCTAssertTrue(app.buttons["Als Spam"].exists)
        let delete = app.buttons["Löschen"]
        XCTAssertTrue(delete.exists, "„Löschen“ fehlt im Menü")
        XCTAssertGreaterThan(delete.frame.minY, app.buttons["Als Spam"].frame.minY)
        bild("01-menue-loeschen", app)
        delete.tap()
        XCTAssertTrue(cell("Angebot Dachrinne", app).waitForNonExistence(timeout: 10), "Löschen lässt die Mail stehen")
        let undo = app.buttons["Rückgängig"]
        warten(undo, 15, "Rückgängig")
        bild("02-geloescht-rueckgaengig", app)
        undo.tap()
        warten(cell("Angebot Dachrinne", app), 30, "Die zurückgeholte Mail")

        // Spam is not marked as spam again.
        open("Junk", app)
        warten(cell("Sie haben gewonnen", app), 60, "Der Spam-Ordner")
        sleep(2)
        openMenu("Sie haben gewonnen", app)
        XCTAssertFalse(app.buttons["Als Spam"].exists, "„Als Spam“ steht im Spam-Ordner")
        XCTAssertTrue(app.buttons["Löschen"].exists)
        bild("03-menue-im-spam-ordner", app)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.92)).tap()
        sleep(1)

        // A draft, swiped a little: the button, then the question.
        open("Entwürfe", app)
        let draft = "Rückfrage zur Rechnung"
        warten(cell(draft, app), 60, "Die Entwürfe")
        sleep(2)
        swipeLeft(draft, to: 0.55, app)
        let button = app.buttons["Verwerfen"]
        warten(button, 5, "Der Knopf")
        XCTAssertFalse(question(app).exists, "Kurzes Wischen fragt schon")
        bild("04-entwurf-kurz-gewischt", app)
        button.tap()
        warten(question(app), 5, "Die Frage nach dem Knopf")
        question(app).buttons["Abbrechen"].tap()
        XCTAssertTrue(question(app).waitForNonExistence(timeout: 5))

        // All the way: the question as well, and the draft is still there.
        sleep(1)
        swipeLeft(draft, to: 0.02, app)
        warten(question(app), 5, "Die Frage nach weitem Wischen")
        sleep(1)
        XCTAssertTrue(cell(draft, app).exists, "Der Entwurf ist schon vor der Antwort weg")
        bild("05-entwurf-frage", app)
        question(app).buttons["Abbrechen"].tap()
        XCTAssertTrue(question(app).waitForNonExistence(timeout: 5))
        sleep(2)
        XCTAssertTrue(cell(draft, app).exists, "Abbrechen hat verworfen")
        bild("06-entwurf-nach-abbrechen", app)

        swipeLeft(draft, to: 0.02, app)
        warten(question(app), 5, "Die Frage")
        question(app).buttons["Verwerfen"].tap()
        XCTAssertTrue(cell(draft, app).waitForNonExistence(timeout: 15), "Verwerfen lässt den Entwurf stehen")
        sleep(3)
        XCTAssertFalse(cell(draft, app).exists, "Der Entwurf ist wieder da")
        XCTAssertTrue(cell("Urlaub im Mai", app).exists, "Der andere Entwurf ist auch weg")
        bild("07-entwurf-verworfen", app)
    }

    @MainActor
    private func question(_ app: XCUIApplication) -> XCUIElement {
        app.alerts["Entwurf verwerfen?"]
    }

    @MainActor
    private func cell(_ subject: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.cells.containing(NSPredicate(format: "label CONTAINS %@", subject)).firstMatch
    }

    @MainActor
    private func openMenu(_ subject: String, _ app: XCUIApplication) {
        cell(subject, app).coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 200, dy: 30)).press(forDuration: 1.2)
        warten(app.buttons["Allen antworten"], 10, "Das Menü")
        sleep(1)
    }

    /// From the right edge to `to`, a share of the width, slowly.
    @MainActor
    private func swipeLeft(_ subject: String, to: CGFloat, _ app: XCUIApplication) {
        let row = cell(subject, app)
        row.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).press(
            forDuration: 0.05,
            thenDragTo: row.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.5)),
            withVelocity: .slow,
            thenHoldForDuration: 0.3
        )
    }

    @MainActor
    private func open(_ folder: String, _ app: XCUIApplication) {
        app.buttons["ordnerWahl"].tap()
        let choice = app.buttons["ordner-\(folder)"]
        warten(choice, 10, "Der Ordner \(folder)")
        choice.tap()
    }
}
