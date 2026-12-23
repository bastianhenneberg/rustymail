import XCTest

/// The arrow at conversations that already have a reply (#11834), light and
/// dark, and a reply written here: the row gets its arrow without anyone
/// refreshing. Runs in either language (`RUSTYMAIL_SPRACHE`), as
/// `RUSTYMAIL_UITEST=AnsweredTour ./build.sh --testserver parity`.
/// The post comes from `docs/answered_testpost.py`, one account per language,
/// because the reply changes it.
final class AnsweredTour: XCTestCase {
    private let language = ProcessInfo.processInfo.environment["RUSTYMAIL_SPRACHE"] ?? "de"
    private var arrow: String { language == "en" ? "Replied" : "Beantwortet" }

    override func setUp() {
        continueAfterFailure = false
    }

    override func tearDown() async throws {
        await MainActor.run { XCUIDevice.shared.appearance = .light }
    }

    @MainActor
    func testListAndReply() throws {
        _ = try testpasswort()
        XCUIDevice.shared.appearance = .light
        let address = "beantwortet-ios-\(language)@localhost"
        let app = XCUIApplication()
        app.launchArguments = [
            "-rm-frisch",
            "-AppleLanguages", "(\(language))",
            "-AppleLocale", language == "en" ? "en_GB" : "de_DE",
        ]
        app.launchEnvironment["RUSTYMAIL_UI_TEST"] = "1"
        app.launch()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address), passwort: address)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(row("Terrasse am Nordhang", app), 60, "Die Testpost")
        sleep(5)

        // Flag set by another program, and an own reply without the flag.
        for answered in ["Termin am Donnerstag", "Terrasse am Nordhang", "Rückfrage zum Pflanzplan"] {
            XCTAssertTrue(row(answered, app).label.contains(arrow), "\(answered): \(row(answered, app).label)")
        }
        // Never answered, only forwarded, and asked again after the reply.
        for open in ["Fotos vom Sommerfest", "Schlüsselübergabe", "Zaun am Hang"] {
            XCTAssertFalse(row(open, app).label.contains(arrow), "\(open): \(row(open, app).label)")
        }
        bild("01-liste-hell", app)
        XCUIDevice.shared.appearance = .dark
        sleep(2)
        bild("02-liste-dunkel", app)
        XCUIDevice.shared.appearance = .light

        row("Fotos vom Sommerfest", app).tap()
        warten(app.buttons["antworten"], 20, "Das Gespräch")
        app.buttons["antworten"].tap()
        let text = app.textViews["text"]
        warten(text, 20, "Die Schreibmaske")
        text.tap()
        text.typeText("Ja, gern!")
        app.buttons["senden"].tap()
        warten(app.staticTexts["leistenText"], 60, "Die Quittung")
        for _ in 0..<3 where !app.buttons["schreiben"].waitForExistence(timeout: 2) {
            app.navigationBars.buttons.element(boundBy: 0).tap()
        }
        let answered = NSPredicate(format: "label CONTAINS %@", arrow)
        let there = expectation(for: answered, evaluatedWith: row("Fotos vom Sommerfest", app))
        wait(for: [there], timeout: 30)
        sleep(5)
        bild("03-nach-der-antwort", app)
    }

    @MainActor
    private func row(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }
}
