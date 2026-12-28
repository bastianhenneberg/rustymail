import XCTest

/// The attachments stand above or below each mail of a conversation, as chosen
/// in the settings, and the choice survives a restart (#12060). Against
/// GreenMail with the mails of `docs/attachment_place_testpost.py`.
final class AttachmentPlaceTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1AboveAndBelow() throws {
        let address = try testpasswort()
        let app = frischStarten()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address), passwort: address)
        anlegen(app)
        warten(app.buttons["einstellungen"], 90, "Das Postfach")

        openConversation(app)
        try expect(below: false, app)
        bild("10-oben", app)

        choose("Unter der Mail", app)
        bild("11-einstellung-unten", app)
        openConversation(app)
        try expect(below: true, app)
        bild("12-unten", app)

        app.terminate()
        app.launchArguments = []
        app.launch()
        openConversation(app)
        try expect(below: true, app)
        bild("13-unten-nach-neustart", app)

        choose("Über der Mail", app)
        bild("14-einstellung-oben", app)
        openConversation(app)
        try expect(below: false, app)
    }

    /// Both mails are open: the first in the original, the second as text.
    @MainActor
    private func expect(below: Bool, _ app: XCUIApplication) throws {
        let sheet = app.webViews.firstMatch
        warten(sheet, 30, "Das Original")
        for _ in 0..<40 where sheet.frame.height <= 20 { Thread.sleep(forTimeInterval: 0.25) }
        sleep(1)
        let text = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "Statik und Zeitplan")).firstMatch
        for (mail, files) in [(sheet, ["Angebot.pdf", "Lageplan.pdf"]), (text, ["Statik.pdf", "Zeitplan.pdf"])] {
            warten(mail, 10, "Die Mail")
            for file in files {
                let row = app.buttons.matching(identifier: "anhang")
                    .containing(NSPredicate(format: "label CONTAINS %@", file)).firstMatch
                warten(row, 10, file)
                if below {
                    XCTAssertGreaterThanOrEqual(row.frame.minY, mail.frame.maxY, "\(file) steht nicht unter der Mail")
                } else {
                    XCTAssertLessThanOrEqual(row.frame.maxY, mail.frame.minY, "\(file) steht nicht über der Mail")
                }
            }
        }
    }

    @MainActor
    private func openConversation(_ app: XCUIApplication) {
        let row = app.collectionViews.buttons
            .containing(NSPredicate(format: "label CONTAINS %@", "Unterlagen Gartenhaus")).firstMatch
        for _ in 0..<3 where !row.waitForExistence(timeout: 5) {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }
        warten(row, 60, "Die Testpost")
        row.tap()
        // Read by now, the first mail opens folded: unfold it.
        let folded = app.buttons["zugeklappt"].firstMatch
        if folded.waitForExistence(timeout: 3) { folded.tap() }
    }

    /// Leaves the settings open.
    @MainActor
    private func choose(_ place: String, _ app: XCUIApplication) {
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["einstellungen"], 20, "Das Postfach")
        app.buttons["einstellungen"].tap()
        let picker = app.buttons["attachmentPlace"]
        _ = picker.waitForExistence(timeout: 5)
        for _ in 0..<6 where !(picker.exists && picker.isHittable) { app.collectionViews.firstMatch.swipeUp() }
        picker.tap()
        warten(app.buttons[place], 10, place)
        app.buttons[place].tap()
        sleep(1)
        XCTAssertTrue(picker.label.contains(place) || (picker.value as? String)?.contains(place) == true, "Gewählt: \(picker.label)")
    }
}
