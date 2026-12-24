import XCTest

/// Wer sich im Rundgang anmeldet.
struct Testkonto {
    let adresse: String
    let benutzer: String
    var imapPort = "3993"
    var smtpPort = "3465"

    static let original = Testkonto(adresse: "original@localhost", benutzer: "original")
}

/// Was die Rundgänge brauchen: die App frisch starten, Felder füllen,
/// Bilder ablegen. Die Bilder holt `build.sh` aus dem Ergebnis.
extension XCTestCase {
    @MainActor
    func frischStarten(testHosts: String? = nil) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-rm-frisch"]
        app.launchEnvironment["RUSTYMAIL_UI_TEST"] = "1"
        // The test build talks to this machine only; anything else is named here.
        app.launchEnvironment["RUSTYMAIL_TEST_HOSTS"] = testHosts
        app.launch()
        return app
    }

    @MainActor
    func bild(_ name: String, _ app: XCUIApplication) {
        let anhang = XCTAttachment(screenshot: app.screenshot())
        anhang.name = name
        anhang.lifetime = .keepAlways
        add(anhang)
    }

    /// Das Passwort des Testkontos kommt aus der Umgebung des Testlaufs, nie aus dem Quelltext.
    func testpasswort() throws -> String {
        guard let passwort = ProcessInfo.processInfo.environment["RUSTYMAIL_TEST_PASSWORT"], !passwort.isEmpty else {
            throw XCTSkip("RUSTYMAIL_TEST_PASSWORT fehlt")
        }
        return passwort
    }

    /// Ein Konto auf dem GreenMail, den `build.sh` auf localhost durchreicht.
    @MainActor
    func greenmailEintragen(_ app: XCUIApplication, konto: Testkonto = .original, passwort: String) {
        if app.windows.firstMatch.frame.width < 380 {
            schmalEintragen(app, konto: konto, passwort: passwort)
            return
        }
        let formular = app.collectionViews.firstMatch
        XCTAssertTrue(app.textFields["adresse"].waitForExistence(timeout: 30), "Einrichtung erscheint nicht")
        eintippen(app.textFields["adresse"], konto.adresse, app)
        eintippen(app.secureTextFields["passwort"], passwort, app)
        eintippen(app.textFields["benutzer"], konto.benutzer, app)
        eintippen(app.textFields["imapHost"], "localhost", app)
        eintippen(app.textFields["imapPort"], konto.imapPort, app)
        if !app.textFields["smtpHost"].isHittable { formular.swipeUp() }
        eintippen(app.textFields["smtpHost"], "localhost", app)
        eintippen(app.textFields["smtpPort"], konto.smtpPort, app)
    }

    /// Wie `greenmailEintragen`, aber jedes Feld mit Zeilenschaltung: Die
    /// Tastatur geht zu, bevor das nächste Feld drankommt. Auf dem iPhone SE
    /// rollt die Form sonst so weit, dass sie die Zeilen darüber entlädt.
    @MainActor
    private func schmalEintragen(_ app: XCUIApplication, konto: Testkonto, passwort: String) {
        warten(app.textFields["adresse"], 30, "Die Einrichtung")
        let felder: [(XCUIElement, String)] = [
            (app.textFields["adresse"], konto.adresse),
            (app.secureTextFields["passwort"], passwort),
            (app.textFields["benutzer"], konto.benutzer),
            (app.textFields["imapHost"], "localhost"),
            (app.textFields["imapPort"], konto.imapPort),
            (app.textFields["smtpHost"], "localhost"),
            (app.textFields["smtpPort"], konto.smtpPort),
        ]
        for (feld, wert) in felder {
            for _ in 0..<3 where !(feld.exists && feld.isHittable) {
                app.collectionViews.firstMatch.swipeUp()
            }
            feld.tap()
            if let alt = feld.value as? String, !alt.isEmpty, alt != feld.placeholderValue, feld.elementType != .secureTextField {
                feld.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: alt.count))
            }
            feld.typeText(wert + "\n")
        }
    }

    /// „Konto anlegen“ liegt unter dem Rand des Formulars: erst hinrollen.
    @MainActor
    func anlegen(_ app: XCUIApplication) {
        let knopf = app.buttons["anlegen"]
        for _ in 0..<4 where !(knopf.exists && knopf.isHittable) {
            app.collectionViews.firstMatch.swipeUp()
        }
        knopf.tap()
    }

    /// Ersetzt den Inhalt eines Feldes.
    @MainActor
    func eintippen(_ feld: XCUIElement, _ text: String, _ app: XCUIApplication) {
        var versuche = 0
        while !feld.isHittable, versuche < 3 {
            app.collectionViews.firstMatch.swipeUp()
            versuche += 1
        }
        feld.tap()
        if let alt = feld.value as? String, !alt.isEmpty, alt != feld.placeholderValue {
            feld.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: alt.count))
        }
        feld.typeText(text)
    }

    /// Schreibt einen Entwurf und schliesst ihn, ohne zu senden.
    @MainActor
    func entwurfAnlegen(an: String, betreff: String, _ app: XCUIApplication) {
        app.buttons["schreiben"].tap()
        warten(app.textFields["an"], 20, "Die Schreibmaske")
        eintippen(app.textFields["an"], an, app)
        eintippen(app.textFields["betreffFeld"], betreff, app)
        app.buttons["schliessen"].tap()
        warten(app.buttons["ordnerWahl"], 20, "Das Postfach")
    }

    @MainActor
    func warten(_ element: XCUIElement, _ sekunden: TimeInterval = 30, _ was: String) {
        XCTAssertTrue(element.waitForExistence(timeout: sekunden), "\(was) erscheint nicht")
    }
}
