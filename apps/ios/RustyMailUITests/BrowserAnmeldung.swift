import XCTest

/// „Mit Microsoft“ / „Mit Google“ gegen den nachgeahmten Anbieter
/// (`docs/oauth_testanbieter.py` auf Port 4790 des Mac) und GreenMail:
/// Knopf → Anmeldeseite im Browser des Systems → Zustimmen → zurück in der
/// App → Postfach. Und: Abbrechen im Anmeldeblatt führt still zurück.
///
/// Läuft nur im Testbau (`build.sh --testserver editor` mit
/// `RUSTYMAIL_UITEST=BrowserAnmeldung`): Nur dort liest der Kern
/// `RUSTYMAIL_TESTANBIETER`.
final class BrowserAnmeldung: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1MitMicrosoftAnmelden() throws {
        let app = starten()
        warten(app.buttons["mitMicrosoft"], 30, "Der Knopf „Mit Microsoft“")
        bild("01-einrichten", app)
        app.buttons["mitMicrosoft"].tap()

        let zustimmen = anmeldeseite(app, "Zustimmen")
        bild("02-anmeldeseite", app)
        zustimmen.tap()

        warten(app.buttons["schreiben"], 60, "Das Postfach nach der Anmeldung")
        warten(app.collectionViews.firstMatch.cells.firstMatch, 60, "Post von original@localhost")
        bild("03-angemeldet", app)
    }

    @MainActor
    func test2AbbrechenFuehrtStillZurueck() throws {
        let app = starten()
        warten(app.buttons["mitGoogle"], 30, "Der Knopf „Mit Google“")
        app.buttons["mitGoogle"].tap()
        _ = anmeldeseite(app, "Zustimmen")
        bild("04-google-anmeldeseite", app)

        // Der Abbrechen-Knopf des Anmeldeblatts gehört dem System.
        let dienst = XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")
        let abbrechen = [app.buttons["Cancel"], app.buttons["Abbrechen"],
                         dienst.buttons["Cancel"], dienst.buttons["Abbrechen"]]
            .first { $0.exists } ?? app.buttons["Cancel"]
        abbrechen.tap()

        warten(app.buttons["mitGoogle"], 30, "Die Knöpfe nach dem Abbrechen")
        XCTAssertFalse(app.staticTexts["anbieterMeldung"].exists, "Abbrechen braucht keine Meldung")
        bild("05-abgebrochen", app)
    }

    @MainActor
    private func starten() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-rm-frisch"]
        app.launchEnvironment["RUSTYMAIL_UI_TEST"] = "1"
        app.launchEnvironment["RUSTYMAIL_TESTANBIETER"] = """
            {"dienst": "http://127.0.0.1:4790", "imap": ["localhost", 3993], \
            "smtp": ["localhost", 3465], "benutzer": "original"}
            """
        app.launch()
        return app
    }

    /// Wartet auf die Anmeldeseite und gibt den Link `text` zurück. Fragt das
    /// System erst „… möchte sich anmelden“, wird das bestätigt. Die Seite
    /// hängt je nach iOS im Baum der App oder in dem des Browser-Dienstes.
    @MainActor
    private func anmeldeseite(_ app: XCUIApplication, _ text: String) -> XCUIElement {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let dienst = XCUIApplication(bundleIdentifier: "com.apple.SafariViewService")
        for _ in 0..<30 {
            for knopf in [springboard.buttons["Continue"], springboard.buttons["Fortfahren"],
                          app.alerts.buttons["Continue"], app.alerts.buttons["Fortfahren"]]
            where knopf.exists {
                knopf.tap()
            }
            if app.links[text].exists { return app.links[text] }
            if dienst.links[text].exists { return dienst.links[text] }
            sleep(1)
        }
        XCTFail("Die Anmeldeseite des Testanbieters erscheint nicht")
        return app.links[text]
    }
}
