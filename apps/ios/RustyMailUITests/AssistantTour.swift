import XCTest

/// The assistant on the iPhone (#11774, A3): a suggested reply with gaps,
/// proofreading and rephrasing with their preview, a suggested folder and
/// none, without consent, and an error. The post comes from
/// `docs/assistant_testpost.py ios-assistent@localhost ios-assistent-en@localhost`, the answers from
/// `docs/assistant_fake_ollama.py` on the same Mac: no real model is asked.
/// Nothing is sent; one conversation is moved, by a tap.
final class AssistantTour: XCTestCase {
    private static let offer = "Angebot Gartenhaus"
    private static let newsletter = "Stauden im Winter"
    private let english = ProcessInfo.processInfo.environment["RUSTYMAIL_SPRACHE"] == "en"
    private var number = 0

    /// One mailbox per language: the tour moves a conversation at its end.
    private var account: Testkonto {
        let address = english ? "ios-assistent-en@localhost" : "ios-assistent@localhost"
        return Testkonto(adresse: address, benutzer: address)
    }

    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Assistant() throws {
        _ = try testpasswort()
        XCUIDevice.shared.appearance = .light
        let app = launch()
        greenmailEintragen(app, konto: account, passwort: account.adresse)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        warten(row(Self.offer, app), 60, "Die Testpost")
        // Folders and Sent come with the first sync.
        sleep(5)

        // Without a source there is no button.
        row(Self.offer, app).tap()
        warten(app.buttons["antworten"], 30, "Das Gespräch")
        sleep(2)
        XCTAssertFalse(app.buttons["assistentMenue"].exists, "Ohne Quelle ein Knopf")
        back(app)

        // A source, but no consent: a hint, and nothing goes out.
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["assistent"], app)
        app.buttons["assistent"].tap()
        ollama("beispiel:1b", app)
        back(app)
        row(Self.offer, app).tap()
        choose("antwortVorschlagen", "Antwort vorschlagen", "Suggest reply", app)
        warten(app.buttons["zuAssistent"], 20, "Der Hinweis ohne Einwilligung")
        picture("ohne-einwilligung", app)
        app.buttons["zuAssistent"].tap()
        let consent = app.switches.matching(identifier: "einwilligung").firstMatch
        reveal(consent, app)
        // Where the element ends and the knob sits differs with the width of the
        // phone: tap from the right until it is on.
        for x in [0.95, 0.88, 0.8, 0.5] where consent.value as? String != "1" {
            consent.coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5)).tap()
            sleep(1)
        }
        XCTAssertEqual(consent.value as? String, "1", "Die Einwilligung ist nicht an: \(consent.frame)")
        picture("einwilligung", app)
        back(app)

        tour("hell", app)
        XCUIDevice.shared.appearance = .dark
        sleep(3)
        tour("dunkel", app)
        XCUIDevice.shared.appearance = .light

        // Refused with 401.
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["assistent"], app)
        app.buttons["assistent"].tap()
        ollama("kaputt:401", app)
        back(app)
        row(Self.offer, app).tap()
        choose("antwortVorschlagen", "Antwort vorschlagen", "Suggest reply", app)
        warten(app.descendants(matching: .any)["zusammenfassungHinweis"].firstMatch, 20, "Der Fehler")
        picture("fehler-401", app)
        back(app)

        // The only move: the tap on the suggested folder.
        app.buttons["einstellungen"].tap()
        reveal(app.buttons["assistent"], app)
        app.buttons["assistent"].tap()
        ollama("beispiel:1b", app)
        back(app)
        row(Self.offer, app).tap()
        choose("ordnerVorschlagen", "Ordner vorschlagen", "Suggest folder", app)
        warten(app.buttons["inOrdnerVerschieben"], 20, "Der Ordnervorschlag")
        app.buttons["inOrdnerVerschieben"].tap()
        warten(app.staticTexts["leistenText"], 20, "Die Leiste nach dem Verschieben")
        picture("verschoben", app)
        sleep(4)
    }

    @MainActor
    private func tour(_ mode: String, _ app: XCUIApplication) {
        // The conversation.
        row(Self.offer, app).tap()
        warten(app.buttons["assistentMenue"], 20, "Der Knopf des Assistenten")
        app.buttons["assistentMenue"].tap()
        sleep(1)
        picture("menue-gespraech-\(mode)", app)
        entry("zusammenfassen", "Zusammenfassen", "Summarize", app).tap()
        warten(app.descendants(matching: .any)["zusammenfassung"].firstMatch, 20, "Die Zusammenfassung")
        picture("zusammenfassung-\(mode)", app)
        app.buttons["zusammenfassungSchliessen"].firstMatch.tap()

        // A suggested reply stands in its card and is revised there; opened, it
        // stands above signature and quote.
        choose("antwortVorschlagen", "Antwort vorschlagen", "Suggest reply", app)
        warten(app.descendants(matching: .any)["vorschlagLaeuft"].firstMatch, 5, "Der laufende Vorschlag")
        picture("antwort-laeuft-\(mode)", app)
        let instruction = app.descendants(matching: .any)["antwortAendernFeld"].firstMatch
        warten(instruction, 20, "Das Feld unter dem Vorschlag")
        XCTAssertFalse(app.textViews["text"].exists, "Der Vorschlag öffnete sich von selbst")
        picture("antwortvorschlag-karte-\(mode)", app)
        instruction.tap()
        instruction.typeText(english ? "suggest two dates" : "zwei Termine vorschlagen")
        app.buttons["antwortAendern"].tap()
        sleep(2)
        picture("antwort-wird-geaendert-\(mode)", app)
        let done = app.staticTexts["eingearbeitet"]
        warten(done, 20, "Der überarbeitete Vorschlag")
        XCTAssertTrue(done.label.contains(english ? "suggest two dates" : "zwei Termine vorschlagen"), done.label)
        XCTAssertTrue(app.staticTexts["antwortvorschlagText"].label.contains("[Termin 2]"), "Der alte Text steht noch da")
        picture("antwort-geaendert-\(mode)", app)
        app.buttons["alsAntwortOeffnen"].tap()
        warten(app.descendants(matching: .any)["vorschlagHinweis"].firstMatch, 20, "Das Antwortfenster")
        sleep(1)
        XCTAssertTrue(app.staticTexts["luecken"].label.contains("[Termin 1] [Termin 2]"), app.staticTexts["luecken"].label)
        picture("antwortvorschlag-luecken-\(mode)", app)

        // Proofreading from the toolbar above the keyboard.
        app.textViews["text"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.05)).tap()
        warten(app.buttons["assistent"], 10, "Der Knopf in der Leiste")
        picture("leiste-\(mode)", app)
        app.buttons["assistent"].tap()
        sleep(1)
        picture("menue-schreiben-\(mode)", app)
        app.buttons[english ? "Proofread" : "Rechtschreibung"].firstMatch.tap()
        warten(app.buttons["ueberarbeitungUebernehmen"], 20, "Die Vorschau")
        picture("rechtschreibung-\(mode)", app)
        app.buttons["ueberarbeitungUebernehmen"].tap()
        warten(app.buttons["ueberarbeitungZurueck"], 10, "„Übernommen“")
        picture("uebernommen-\(mode)", app)
        XCTAssertTrue(text(app).contains("passt gut"), text(app))
        app.buttons["ueberarbeitungZurueck"].tap()
        sleep(1)
        XCTAssertTrue(text(app).contains("past gut"), text(app))

        // Rephrasing from „Mehr“, discarded.
        formMenu(app).tap()
        sleep(1)
        picture("menue-mehr-\(mode)", app)
        app.buttons[english ? "shorter" : "kürzer"].firstMatch.tap()
        warten(app.buttons["ueberarbeitungVerwerfen"], 20, "Die Vorschau")
        picture("umformulieren-\(mode)", app)
        app.buttons["ueberarbeitungVerwerfen"].tap()
        sleep(1)
        XCTAssertTrue(text(app).contains("past gut"), text(app))
        app.buttons["schliessen"].firstMatch.tap()

        // A folder, only shown.
        choose("ordnerVorschlagen", "Ordner vorschlagen", "Suggest folder", app)
        warten(app.buttons["inOrdnerVerschieben"], 20, "Der Ordnervorschlag")
        picture("ordnervorschlag-\(mode)", app)
        app.buttons["zusammenfassungSchliessen"].firstMatch.tap()
        back(app)

        // And none.
        row(Self.newsletter, app).tap()
        choose("ordnerVorschlagen", "Ordner vorschlagen", "Suggest folder", app)
        warten(app.staticTexts[english ? "No fitting folder" : "Kein passender Ordner"], 20, "„Kein passender Ordner“")
        picture("kein-ordner-\(mode)", app)
        back(app)
    }

    // MARK: Helpers

    @MainActor
    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = [
            "-rm-frisch",
            "-AppleLanguages", english ? "(en)" : "(de)",
            "-AppleLocale", english ? "en_GB" : "de_DE",
        ]
        app.launchEnvironment["RUSTYMAIL_UI_TEST"] = "1"
        app.launch()
        return app
    }

    /// The fake Ollama with this model, on the assistant's page.
    @MainActor
    private func ollama(_ model: String, _ app: XCUIApplication) {
        warten(app.buttons["Ollama"], 10, "Die Wahl der Quelle")
        app.buttons["Ollama"].tap()
        let address = app.textFields["ollamaAdresse"]
        warten(address, 10, "Das Feld für die Adresse")
        address.tap()
        address.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 60) + "http://127.0.0.1:11999\n")
        let choice = app.buttons["ollamaModell"]
        warten(choice, 30, "Die Modelle")
        if !choice.label.contains(model) {
            choice.tap()
            warten(app.buttons[model], 10, "Das Modell \(model)")
            app.buttons[model].tap()
        }
        app.buttons["ollamaSpeichern"].tap()
        sleep(2)
    }

    /// An entry of the assistant's menu in the conversation.
    @MainActor
    private func choose(_ id: String, _ german: String, _ englishLabel: String, _ app: XCUIApplication) {
        warten(app.buttons["assistentMenue"], 20, "Der Knopf des Assistenten")
        app.buttons["assistentMenue"].tap()
        sleep(1)
        entry(id, german, englishLabel, app).tap()
    }

    /// „Mehr“ of the compose form. The conversation below the sheet has one
    /// too, and its place is that of „Senden“: a tap on that one would send.
    @MainActor
    private func formMenu(_ app: XCUIApplication) -> XCUIElement {
        let send = app.buttons["senden"].firstMatch
        let bar = app.navigationBars.containing(.button, identifier: "senden").firstMatch
        let menu = bar.buttons["mehr"].firstMatch
        warten(menu, 5, "„Mehr“ im Schreibfenster")
        XCTAssertFalse(send.frame.contains(CGPoint(x: menu.frame.midX, y: menu.frame.midY)), "„Mehr“ liegt auf „Senden“")
        return menu
    }

    /// By identifier, or by label where the menu does not pass it on.
    @MainActor
    private func entry(_ id: String, _ german: String, _ englishLabel: String, _ app: XCUIApplication) -> XCUIElement {
        app.buttons[id].exists ? app.buttons[id].firstMatch : app.buttons[english ? englishLabel : german].firstMatch
    }

    @MainActor
    private func text(_ app: XCUIApplication) -> String {
        app.textViews["text"].value as? String ?? ""
    }

    @MainActor
    private func row(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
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

    @MainActor
    private func picture(_ name: String, _ app: XCUIApplication) {
        number += 1
        bild(String(format: "%02d-ios-%@-%@", number, english ? "en" : "de", name), app)
    }
}
