import XCTest

/// What the iPhone gains with #11776, against GreenMail: the timeline, the
/// count in the list, the order, approved senders, attachments, choosing
/// several, the mail font and the signature kind — light and dark. The post
/// comes from `docs/parity_testpost.py`.
final class ParityTour: XCTestCase {
    private static let account = Testkonto(adresse: "ios-abgleich@localhost", benutzer: "ios-abgleich@localhost")
    private static let conversation = "Terrasse am Nordhang"

    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Tour() throws {
        let app = try setUpAccount()
        tour(app, dark: false)
        choose("Dunkel", app)
        tour(app, dark: true)
        choose("Hell", app)
        once(app)
    }

    /// The screens shown in both appearances; `dark` only names the pictures.
    @MainActor
    private func tour(_ app: XCUIApplication, dark: Bool) {
        let mode = dark ? "dunkel" : "hell"

        // 2 — The count in the list, own replies from Sent included.
        let thread = row(Self.conversation, app)
        warten(thread, 30, "Das Gespräch")
        // The row reads as one element; the count is part of its label.
        XCTAssertTrue(thread.label.contains(" Nachrichten"), "Keine Zahl in der Liste: \(thread.label)")
        picture("90-liste-zahl-\(mode)", app)

        // 1 — The timeline: opens at the first unread, with its day row.
        thread.tap()
        warten(app.descendants(matching: .any)["tag"].firstMatch, 30, "Eine Tageszeile")
        waitForOriginal(app)
        sleep(2)
        picture("91-zeitleiste-ungelesen-\(mode)", app)
        for _ in 0..<4 { app.swipeDown() }
        sleep(1)
        picture("92-zeitleiste-anfang-\(mode)", app)
        // The end of the mail stays readable above the floating buttons.
        for _ in 0..<8 { app.swipeUp() }
        sleep(1)
        picture("113-gespraech-ende-\(mode)", app)
        back(app)
        // And the end of the list.
        warten(thread, 10, "Das Postfach")
        for _ in 0..<12 { app.swipeUp() }
        sleep(1)
        warten(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", "Anfrage 30")).firstMatch, 10, "Das Ende der langen Liste")
        picture("114-liste-ende-\(mode)", app)
        for _ in 0..<12 { app.swipeDown() }
        sleep(1)

        // 3 — Settings → Lesen, and the timeline the other way round.
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["reihenfolge"], app)
        app.buttons["reihenfolge"].tap()
        warten(app.buttons["Neueste zuerst"], 10, "„Neueste zuerst“")
        app.buttons["Neueste zuerst"].tap()
        sleep(1)
        picture("93-einstellungen-lesen-\(mode)", app)
        back(app)
        thread.tap()
        warten(app.descendants(matching: .any)["tag"].firstMatch, 30, "Eine Tageszeile")
        for _ in 0..<4 { app.swipeDown() }
        sleep(1)
        picture("94-zeitleiste-neueste-zuerst-\(mode)", app)
        back(app)
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["reihenfolge"], app)
        app.buttons["reihenfolge"].tap()
        app.buttons["Älteste zuerst"].tap()
        back(app)

        // 5 — Attachments: the list in the message, then Quick Look.
        self.row("Pflanzplan Nordhang", app).tap()
        let attachment = app.buttons.matching(identifier: "anhang").firstMatch
        warten(attachment, 30, "Der Anhang")
        sleep(1)
        picture("95-anhang-\(mode)", app)
        attachment.tap()
        sleep(3)
        picture("96-quicklook-\(mode)", app)
        closeQuickLook(app)
        back(app)

        // 6 — Choosing several.
        app.buttons["auswaehlen"].tap()
        warten(app.buttons["auswahlFertig"], 10, "Die Auswahl")
        // While choosing, rows are cells, not buttons.
        cell("Lena Sommer", app).tap()
        cell("Schlüsselübergabe", app).tap()
        sleep(1)
        picture("97-auswahl-\(mode)", app)
        XCTAssertTrue(app.navigationBars["2 ausgewählt"].exists, "Die Zahl der Gewählten im Titel")
        app.buttons["auswahlMehr"].tap()
        sleep(1)
        picture("98-auswahl-mehr-\(mode)", app)
        // Back out of the menu without acting, then end choosing.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.6)).tap()
        sleep(1)
        app.buttons["auswahlFertig"].tap()

        // 6 — The context menu of a row.
        self.row("Lena Sommer", app).press(forDuration: 1.2)
        warten(app.buttons["Allen antworten"], 10, "Das Kontextmenü")
        sleep(1)
        picture("99-kontextmenue-\(mode)", app)
        // Close the menu on the dimmed list beside it, not in the status bar.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.8)).tap()
        sleep(1)
        warten(app.buttons["einstellungen"], 10, "Das Postfach ohne Kontextmenü")
    }

    /// What is shown once, in light.
    @MainActor
    private func once(_ app: XCUIApplication) {
        // 4 — Approve a sender: the images load at once, the bar offers the way back.
        row("Stauden im Winter", app).tap()
        warten(app.buttons["bilderLaden"], 30, "Der Hinweis auf gesperrte Bilder")
        app.buttons["viewOptions"].firstMatch.tap()
        warten(app.buttons["bilderImmer"], 10, "„Immer von … laden“")
        waitForOriginal(app)
        picture("100-bilder-gesperrt", app)
        app.buttons["bilderImmer"].tap()
        sleep(2)
        waitForOriginal(app)
        picture("101-bilder-freigegeben", app)
        back(app)
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["bilderfreigaben"], app)
        app.buttons["bilderfreigaben"].tap()
        let approved = app.staticTexts.matching(identifier: "freigabe").firstMatch
        warten(approved, 10, "Der freigegebene Absender")
        XCTAssertEqual(approved.label, "post@stauden.example")
        picture("102-bilderfreigaben", app)
        // One step back: to the settings, where the mail font is.
        app.navigationBars.buttons.element(boundBy: 0).tap()

        // 7 — The mail font, seen on a mail without one of its own.
        reveal(app.buttons["mailschrift"], app)
        app.buttons["mailschrift"].tap()
        app.buttons["Mit Serifen"].tap()
        sleep(1)
        picture("103-mailschrift", app)
        back(app)
        row("Stauden im Winter", app).tap()
        sleep(3)
        picture("104-mailschrift-serif", app)
        back(app)

        // 5 — Forwarding carries the attachment along: it stands under the subject.
        row("Pflanzplan Nordhang", app).press(forDuration: 1.2)
        warten(app.buttons["Weiterleiten"], 10, "Das Kontextmenü")
        app.buttons["Weiterleiten"].tap()
        warten(app.descendants(matching: .any)["entwurfAnhang"].firstMatch, 20, "Der Anhang in der Schreibmaske")
        sleep(1)
        picture("105-weiterleiten-anhang", app)
        app.buttons["anhaengen"].tap()
        // The file picker comes from another process and takes its time.
        let cancel = app.buttons.matching(NSPredicate(format: "label IN %@", ["Abbrechen", "Cancel"])).firstMatch
        warten(cancel, 20, "Die Dateiauswahl")
        sleep(2)
        picture("106-dateiwahl", app)
        cancel.tap()
        let gone = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: cancel)
        XCTAssertEqual(XCTWaiter().wait(for: [gone], timeout: 10), .completed, "Die Dateiauswahl schließt nicht")
        sleep(1)
        app.buttons["schliessen"].tap()
        warten(app.buttons["schreiben"], 20, "Das Postfach")

        // 7 — The signature kind.
        app.buttons["einstellungen"].tap()
        let account = app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", Self.account.adresse)).firstMatch
        warten(account, 10, "Das Konto")
        account.tap()
        let kind = app.descendants(matching: .any)["signaturArt"].firstMatch
        warten(kind, 10, "Die Art der Signatur")
        reveal(kind, app)
        sleep(1)
        picture("107-signatur-art", app)
        back(app)

        // 8 — The assistant. Nothing goes out: first without consent, then
        // Claude without a key.
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["assistent"], app)
        app.buttons["assistent"].tap()
        warten(app.buttons["Claude"], 10, "Die Wahl der Quelle")
        sleep(1)
        picture("108-assistent-aus", app)
        app.buttons["Claude"].tap()
        warten(app.secureTextFields["schluessel"], 10, "Das Feld für den Schlüssel")
        sleep(1)
        picture("109-assistent-claude", app)
        back(app)
        row(Self.conversation, app).tap()
        warten(app.buttons["assistentMenue"], 20, "„Zusammenfassen“")
        summarize(app)
        warten(app.descendants(matching: .any)["zusammenfassungHinweis"].firstMatch, 20, "Der Hinweis ohne Einwilligung")
        sleep(1)
        picture("110-zusammenfassen-ohne-einwilligung", app)
        app.buttons["zuAssistent"].tap()
        let consent = app.switches.matching(identifier: "einwilligung").firstMatch
        reveal(consent, app)
        consent.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        sleep(1)
        picture("111-assistent-konto-eingeschaltet", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["assistentMenue"], 20, "Zurück im Gespräch")
        summarize(app)
        warten(app.buttons["zuAssistent"], 20, "Der Fehler ohne Schlüssel")
        sleep(1)
        picture("112-zusammenfassen-ohne-schluessel", app)

        // 9 — A real summary from Ollama on kiserver over NetBird, of the
        // invented conversation. One model call per tour.
        app.buttons["zuAssistent"].tap()
        warten(app.buttons["Ollama"], 10, "Die Wahl der Quelle")
        app.buttons["Ollama"].tap()
        let address = app.textFields["ollamaAdresse"]
        warten(address, 10, "Das Feld für die Adresse")
        address.tap()
        address.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 60) + Self.ollama + "\n")
        let model = app.buttons["ollamaModell"]
        warten(model, 30, "Die Modelle von Ollama")
        if !model.label.contains(Self.ollamaModel) {
            model.tap()
            warten(app.buttons[Self.ollamaModel], 10, "Das Modell \(Self.ollamaModel)")
            app.buttons[Self.ollamaModel].tap()
        }
        app.buttons["ollamaSpeichern"].tap()
        sleep(2)
        // A new target: the consent has to be given again.
        let consentAgain = app.switches.matching(identifier: "einwilligung").firstMatch
        reveal(consentAgain, app)
        if (consentAgain.value as? String) != "1" {
            consentAgain.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
            sleep(1)
        }
        picture("115-assistent-ollama", app)
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["assistentMenue"], 20, "Zurück im Gespräch")
        summarize(app)
        // A small model on a home server: give it time.
        warten(app.descendants(matching: .any)["zusammenfassung"].firstMatch, 300, "Die Zusammenfassung von Ollama")
        sleep(1)
        picture("116-zusammenfassung-ollama", app)
        back(app)
    }

    // MARK: Helpers

    /// kiserver's Ollama over NetBird, and its model (keeper, 23.12.2026).
    static let ollama = "http://100.97.10.160:11434"
    static let ollamaModel = "qwen3:8b"

    /// The first entry of the assistant's menu.
    @MainActor
    private func summarize(_ app: XCUIApplication) {
        app.buttons["assistentMenue"].tap()
        let entry = app.buttons["Zusammenfassen"].firstMatch
        warten(entry, 5, "„Zusammenfassen“")
        entry.tap()
    }

    @MainActor
    private func setUpAccount() throws -> XCUIApplication {
        _ = try testpasswort()
        let app = frischStarten(testHosts: Self.ollama)
        // GreenMail takes the address as the password of an account it made itself.
        greenmailEintragen(app, konto: Self.account, passwort: Self.account.adresse)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(row("Pflanzplan Nordhang", app), 60, "Die Testpost")
        // Sent comes after the first sync; then the count includes own replies.
        sleep(5)
        return app
    }

    @MainActor
    private func row(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    /// The original is there and has its height (WebKit takes a few seconds under XCUITest).
    @MainActor
    private func waitForOriginal(_ app: XCUIApplication) {
        let sheet = app.webViews.firstMatch
        warten(sheet, 30, "Das Original")
        for _ in 0..<40 where !(sheet.exists && sheet.frame.height > 20) { Thread.sleep(forTimeInterval: 0.25) }
        sleep(1)
    }

    @MainActor
    private func cell(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.cells.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    /// Settings are longer than the screen: roll until the element can be tapped.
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

    @MainActor
    private func closeQuickLook(_ app: XCUIApplication) {
        for label in ["Fertig", "Done", "Schließen", "Close"] where app.buttons[label].exists {
            app.buttons[label].tap()
            sleep(1)
            return
        }
        app.swipeDown()
        sleep(1)
    }

    @MainActor
    private func choose(_ appearance: String, _ app: XCUIApplication) {
        app.buttons["einstellungen"].tap()
        warten(app.buttons[appearance], 10, "„\(appearance)“")
        app.buttons[appearance].tap()
        sleep(1)
        back(app)
    }

    @MainActor
    private func picture(_ name: String, _ app: XCUIApplication) {
        bild(name, app)
    }
}
