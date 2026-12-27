import XCTest

/// "Papierkorb leeren" (#12027): the button, the question, the empty trash.
/// Against GreenMail with the mails of `docs/empty_trash_testpost.py`, IMAPS
/// on 18993 and SMTPS on 18465.
final class EmptyTrashTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1TheTrashIsEmptiedAfterTheQuestion() throws {
        XCUIDevice.shared.appearance = .light
        let app = frischStarten()
        // GreenMail takes the address as the password.
        let address = try testpasswort()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address, imapPort: "18993", smtpPort: "18465"), passwort: address)
        anlegen(app)
        warten(row("Treffen am Donnerstag", app), 90, "Der Posteingang")
        XCTAssertFalse(app.buttons["emptyTrash"].exists, "Der Knopf steht auch im Posteingang")

        open("Trash", app)
        warten(row("Nur heute", app), 60, "Der Papierkorb")
        let button = app.buttons["emptyTrash"]
        warten(button, 10, "Der Knopf")
        sleep(1)
        bild("170-knopf", app)

        button.tap()
        let question = app.alerts["3 Mails endgültig löschen?"]
        warten(question, 20, "Die Rückfrage")
        sleep(1)
        bild("171-rueckfrage", app)
        question.buttons["Abbrechen"].tap()
        XCTAssertTrue(question.waitForNonExistence(timeout: 5))
        XCTAssertTrue(row("Nur heute", app).exists, "Abbrechen hat gelöscht")

        button.tap()
        warten(question, 20, "Die Rückfrage")
        question.buttons["Endgültig löschen"].tap()
        XCTAssertTrue(row("Nur heute", app).waitForNonExistence(timeout: 30), "Die Mails sind noch da")
        XCTAssertTrue(button.waitForNonExistence(timeout: 10), "Der Knopf steht im leeren Papierkorb")
        sleep(1)
        bild("172-leer", app)

        open("Posteingang", app)
        warten(row("Treffen am Donnerstag", app), 30, "Der Posteingang danach")
        XCTAssertTrue(row("Angebot Dachrinne", app).exists)
        XCTAssertTrue(row("Fotos vom Wochenende", app).exists)
        bild("173-posteingang", app)
    }

    @MainActor
    private func open(_ folder: String, _ app: XCUIApplication) {
        app.buttons["ordnerWahl"].tap()
        let choice = app.buttons["ordner-\(folder)"]
        warten(choice, 10, "Der Ordner \(folder)")
        choice.tap()
    }

    @MainActor
    private func row(_ subject: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", subject)).firstMatch
    }
}
