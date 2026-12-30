import XCTest

/// A tap on the sender of an open mail shows the address, the rest of the header
/// folds, and a folded mail opens wherever it is tapped (#2057). Against
/// GreenMail with the mails of `docs/sender_address_testpost.py`.
final class SenderAddressTour: XCTestCase {
    private let long = "rechnungen.und.mahnungen.kundenservice@abrechnung.stadtwerke-musterhausen.example"

    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1TheNameShowsTheAddress() throws {
        let account = try testpasswort()
        let app = frischStarten()
        greenmailEintragen(app, konto: Testkonto(adresse: account, benutzer: account), passwort: account)
        anlegen(app)
        let row = app.collectionViews.buttons
            .containing(NSPredicate(format: "label CONTAINS %@", "Abschlag Januar")).firstMatch
        warten(row, 90, "Die Testpost")
        row.tap()

        // Both mails are unread, so both are open.
        let names = app.buttons.matching(identifier: "senderName")
        warten(names.element(boundBy: 1), 30, "Die zweite offene Mail")
        let name = names.element(boundBy: 0)
        let recipients = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "an ")).firstMatch
        let before = recipients.frame
        bild("01-vor-dem-tippen", app)

        name.tap()
        let address = app.staticTexts[long]
        warten(address, 5, "Die ganze Adresse")
        XCTAssertEqual(recipients.frame, before, "Der Kopf hat sich verschoben")
        XCTAssertEqual(names.count, 2, "Tippen auf den Namen klappt zu")
        bild("02-adresse", app)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
        XCTAssertTrue(address.waitForNonExistence(timeout: 5), "Die Adresse geht nicht zu")

        // The line of the recipients belongs to the rest of the header.
        app.buttons["zuklappen"].firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.85)).tap()
        let folded = app.buttons["zugeklappt"].firstMatch
        warten(folded, 5, "Die zugeklappte Mail")
        XCTAssertFalse(address.exists)
        bild("03-zugeklappt", app)

        // On the name of the folded mail.
        folded.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.3)).tap()
        XCTAssertTrue(folded.waitForNonExistence(timeout: 5), "Tippen auf den Namen klappt nicht auf")
        XCTAssertFalse(address.exists)
    }
}
