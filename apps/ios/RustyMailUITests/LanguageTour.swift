import XCTest

/// The same screens in German and in English (#11774): mailbox, conversation,
/// writing, settings, assistant, choosing several and one error. It finds
/// everything by identifier or by invented test data, never by a label, so it
/// runs in either language and on the state before the translation. The
/// language comes from `RUSTYMAIL_SPRACHE` (build.sh), German if unset.
/// The post comes from `docs/parity_testpost.py ios-sprache@localhost`.
/// Nothing is sent and nothing reaches a model.
final class LanguageTour: XCTestCase {
    private static let account = Testkonto(adresse: "ios-sprache@localhost", benutzer: "ios-sprache@localhost")

    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Screens() throws {
        _ = try testpasswort()
        let app = launch()

        // An error: the IMAP port points nowhere.
        var wrong = Self.account
        wrong.imapPort = "1"
        greenmailEintragen(app, konto: wrong, passwort: wrong.adresse)
        anlegen(app)
        warten(app.staticTexts["einrichtenMeldung"], 60, "Die Fehlermeldung")
        reveal(app.staticTexts["einrichtenMeldung"], app)
        sleep(1)
        bild("01-fehler-einrichten", app)

        // Now the right port.
        eintippen(app.textFields["imapPort"], "3993", app)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(row("Pflanzplan Nordhang", app), 60, "Die Testpost")
        sleep(5)
        bild("02-postfach", app)

        // A conversation and its menu.
        row("Terrasse am Nordhang", app).tap()
        warten(app.descendants(matching: .any)["tag"].firstMatch, 30, "Eine Tageszeile")
        sleep(3)
        bild("03-gespraech", app)
        app.buttons["mehr"].firstMatch.tap()
        sleep(1)
        bild("04-gespraech-mehr", app)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.95)).tap()
        sleep(1)
        back(app)

        // Writing, closed again without a word.
        app.buttons["schreiben"].tap()
        warten(app.textFields["an"], 20, "Die Schreibmaske")
        sleep(1)
        bild("05-schreiben", app)
        app.buttons["schliessen"].tap()
        back(app)

        // Settings and the assistant.
        app.buttons["einstellungen"].tap()
        sleep(1)
        bild("06-einstellungen", app)
        reveal(app.buttons["assistent"], app)
        app.buttons["assistent"].tap()
        warten(app.buttons["Claude"], 10, "Die Wahl der Quelle")
        sleep(1)
        bild("07-assistent", app)
        back(app)

        // Choosing several, and the menu for them.
        app.buttons["auswaehlen"].tap()
        warten(app.buttons["auswahlFertig"], 10, "Die Auswahl")
        cell("Lena Sommer", app).tap()
        cell("Schlüsselübergabe", app).tap()
        sleep(1)
        bild("08-auswahl", app)
        app.buttons["auswahlMehr"].tap()
        sleep(1)
        bild("09-auswahl-mehr", app)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.6)).tap()
        sleep(1)
        app.buttons["auswahlFertig"].tap()

        // The context menu of a row.
        row("Lena Sommer", app).press(forDuration: 1.2)
        sleep(2)
        bild("10-kontextmenue", app)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.8)).tap()
    }

    // MARK: Helpers

    /// A fresh start in the language of the run.
    @MainActor
    private func launch() -> XCUIApplication {
        let language = ProcessInfo.processInfo.environment["RUSTYMAIL_SPRACHE"] ?? "de"
        let app = XCUIApplication()
        app.launchArguments = [
            "-rm-frisch",
            "-AppleLanguages", "(\(language))",
            "-AppleLocale", language == "en" ? "en_GB" : "de_DE",
        ]
        app.launchEnvironment["RUSTYMAIL_UI_TEST"] = "1"
        app.launch()
        return app
    }

    @MainActor
    private func row(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    @MainActor
    private func cell(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.cells.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    @MainActor
    private func reveal(_ element: XCUIElement, _ app: XCUIApplication) {
        _ = element.waitForExistence(timeout: 3)
        for _ in 0..<6 where !(element.exists && element.isHittable) {
            app.collectionViews.firstMatch.swipeUp()
        }
        warten(element, 5, "\(element)")
    }

    @MainActor
    private func back(_ app: XCUIApplication) {
        for _ in 0..<3 where !app.buttons["schreiben"].waitForExistence(timeout: 2) {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }
        warten(app.buttons["schreiben"], 10, "Das Postfach")
    }
}
