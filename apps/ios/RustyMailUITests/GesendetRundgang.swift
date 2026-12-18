import XCTest

/// Bug #1875: Eine eben an sich selbst gesendete Mail öffnet sich aus dem
/// Posteingang beim ersten Tipp — auch wenn der Tipp neben den Text der
/// Zeile fällt. Gegen GreenMail (`build.sh --testserver gesendet`).
///
/// Die Ursache war die Zeile selbst: Ein Knopf im Stil `.plain` nimmt nur
/// Tipps auf das an, was er zeichnet. Bei einem kurzen Betreff traf der Tipp
/// in die Mitte der Zeile die leere Fläche daneben, und nichts geschah.
final class GesendetRundgang: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func testEigeneMailOeffnetBeimErstenTipp() throws {
        let passwort = try testpasswort()
        let app = frischStarten()
        greenmailEintragen(app, passwort: passwort)
        let anlegen = app.buttons["anlegen"]
        for _ in 0..<4 where !(anlegen.exists && anlegen.isHittable) {
            app.collectionViews.firstMatch.swipeUp()
        }
        anlegen.tap()
        warten(app.buttons["schreiben"], 60, "Das Postfach")

        // Ein Betreff, den kein früherer Lauf trägt: GreenMail behält alles.
        let betreff = "Kurz \(Int(Date().timeIntervalSince1970) % 100_000)"
        app.buttons["schreiben"].tap()
        warten(app.textFields["an"], 20, "Die Schreibmaske")
        eintippen(app.textFields["an"], "original@localhost", app)
        eintippen(app.textFields["betreffFeld"], betreff, app)
        let text = app.textViews["text"]
        text.tap()
        text.typeText("Gleich wieder öffnen.")
        app.buttons["senden"].tap()
        warten(app.staticTexts["leistenText"], 60, "Die Quittung")

        let mail = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", betreff)).firstMatch
        for _ in 0..<12 where !mail.waitForExistence(timeout: 5) {
            app.collectionViews.firstMatch.swipeDown()
        }
        warten(mail, 10, "Die gesendete Mail im Posteingang")
        bild("11-liste-mit-eigenpost", app)

        // Rechts neben dem kurzen Betreff, auf Höhe des Betreffs: Dort steht
        // nichts — die Zeile muss trotzdem aufgehen.
        mail.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.55)).tap()
        warten(app.buttons["antworten"], 10, "Das Gespräch nach dem ersten Tipp")
        warten(app.staticTexts[betreff], 10, "Der Betreff im Gespräch")
        bild("12-eigenpost-offen", app)
    }
}
