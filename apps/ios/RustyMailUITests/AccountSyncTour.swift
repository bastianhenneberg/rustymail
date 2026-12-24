import XCTest

/// "Jetzt abgleichen" at the account in the folder sheet (#11907), against
/// GreenMail behind `docs/account_sync_proxy.py`: IMAPS on 5993, its control
/// port on 5792, GreenMail's own SMTPS on 5465. The proxy hides IDLE, so new mail comes by the button or
/// after a minute.
final class AccountSyncTour: XCTestCase {
    private let first = "ios-neuladen@localhost"
    private let second = "ios-buero@localhost"

    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1NewMailFailureAndBack() throws {
        defer { XCUIDevice.shared.appearance = .light }
        try proxy("pass")
        try proxy("mail/ios-neuladen/Erste")
        try proxy("mail/ios-buero/Rechnung")
        XCUIDevice.shared.appearance = .light
        let app = frischStarten()
        signIn(app, second)
        warten(row("Rechnung", app), 60, "Die Post des ersten Kontos")
        app.buttons["ordnerWahl"].tap()
        warten(app.buttons["sync-\(second)"], 10, "Der Knopf bei nur einem Konto")
        app.swipeUp()
        app.buttons["Konto hinzufügen"].tap()
        signIn(app, first)
        warten(app.buttons["ordnerWahl"], 60, "Das Postfach")
        app.buttons["ordnerWahl"].tap()
        let choose = app.buttons[first].firstMatch
        warten(choose, 10, "Das zweite Konto")
        choose.tap()
        warten(row("Erste", app), 60, "Die Post des zweiten Kontos")

        // A second session puts a mail into the inbox; the button brings it.
        try proxy("mail/ios-neuladen/Nachschlag")
        XCTAssertFalse(row("Nachschlag", app).waitForExistence(timeout: 3), "Ohne Druck schon da")
        app.buttons["ordnerWahl"].tap()
        let button = app.buttons["sync-\(first)"]
        warten(button, 10, "Der Knopf")
        bild("150-knopf", app)

        try proxy("hold")
        button.tap()
        XCTAssertTrue(waitFor(button, "enabled == false", 5), "Der Knopf läuft nicht")
        XCTAssertTrue(app.buttons["sync-\(second)"].isEnabled, "Der Knopf des anderen Kontos")
        sleep(1)
        // Twice: the icon stands at another angle in the second one.
        bild("151-laeuft-a", app)
        bild("151-laeuft-b", app)
        let released = Date()
        try proxy("pass")
        XCTAssertTrue(waitFor(button, "enabled == true", 30), "Der Abgleich endet nicht")
        print("ACCOUNT SYNC: \(Date().timeIntervalSince(released)) s until done")
        app.buttons["Fertig"].firstMatch.tap()
        XCTAssertTrue(row("Nachschlag", app).waitForExistence(timeout: 3), "Die neue Mail fehlt")
        bild("152-neue-mail", app)

        try proxy("down")
        app.buttons["ordnerWahl"].tap()
        button.tap()
        let failure = app.descendants(matching: .any)["syncFailed-\(first)"].firstMatch
        warten(failure, 60, "Der Fehler am Konto")
        bild("153-fehler", app)
        // An open sheet keeps its appearance: open it again for the dark one.
        app.buttons["Fertig"].firstMatch.tap()
        XCUIDevice.shared.appearance = .dark
        app.buttons["ordnerWahl"].tap()
        warten(failure, 10, "Der Fehler nach dem Wiederöffnen")
        bild("154-fehler-dunkel", app)

        try proxy("pass")
        button.tap()
        XCTAssertTrue(failure.waitForNonExistence(timeout: 30), "Der Fehler bleibt stehen")
    }

    @MainActor
    private func signIn(_ app: XCUIApplication, _ address: String) {
        let account = Testkonto(adresse: address, benutzer: address, imapPort: "5993", smtpPort: "5465")
        greenmailEintragen(app, konto: account, passwort: address)
        anlegen(app)
    }

    @MainActor
    private func row(_ subject: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", subject)).firstMatch
    }

    @MainActor
    private func waitFor(_ element: XCUIElement, _ condition: String, _ seconds: TimeInterval) -> Bool {
        let expectation = XCTNSPredicateExpectation(predicate: NSPredicate(format: condition), object: element)
        return XCTWaiter.wait(for: [expectation], timeout: seconds) == .completed
    }

    private func proxy(_ word: String) throws {
        let address = try XCTUnwrap(URL(string: "http://localhost:5792/\(word)"))
        _ = try Data(contentsOf: address)
    }
}
