import XCTest

/// Der Editor (#11456) gegen GreenMail: Signatur mit Tabelle importieren,
/// formatiert schreiben (Fett, Liste, Link, Bild), senden, die Antwort mit
/// formatiertem Zitat, dunkel. Dazu die Messung des Tippens nach 5000 Wörtern
/// und die Maske auf einem schmalen Telefon. Jeder Schritt legt ein Bild ab.
final class EditorRundgang: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    static let betreff = "Editor vom iPhone"

    @MainActor
    func test1Editor() throws {
        let app = try einrichten(frischStarten())

        // 1 — Signatur: eine Tabelle importieren, sie bleibt bewahrt.
        app.buttons["einstellungen"].tap()
        let konto = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "original@localhost")).firstMatch
        warten(konto, 10, "Das Konto in den Einstellungen")
        konto.tap()
        let importieren = app.buttons["signaturImport"]
        if !importieren.waitForExistence(timeout: 10) { app.collectionViews.firstMatch.swipeUp() }
        warten(importieren, 10, "„Signatur importieren“")
        importieren.tap()
        app.buttons["HTML einfügen …"].tap()
        let quelle = app.textViews["htmlQuelle"]
        warten(quelle, 10, "Das HTML-Feld")
        fokussieren(quelle)
        quelle.typeText(
            "<table border=1><tr><td><b>Bastian Test</b><br>RustyMail</td>"
                + "<td>Tel. 0123 456<br><a href=https://rustymail.example>rustymail.example</a></td></tr></table>"
                + "<p><i>Gesendet mit RustyMail</i></p>"
        )
        app.buttons["htmlUebernehmen"].tap()
        let signatur = app.textViews["signatur"]
        warten(signatur, 10, "Der Signatur-Editor")
        sleep(2) // der Schnappschuss der bewahrten Tabelle
        sleep(2)
        bild("11-signatur-importiert", app)
        // Im Editor weiterschreiben: unter der Tabelle, fett.
        signatur.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.95)).tap()
        signatur.typeText("\n")
        app.buttons["fett"].tap()
        signatur.typeText("Grüße")
        bild("12-signatur-editor", app)
        XCTAssertTrue((signatur.value as? String)?.contains("Grüße") == true, "Signatur: \(signatur.value ?? "")")
        app.navigationBars.buttons["Sichern"].tap()
        warten(app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "original@localhost")).firstMatch, 20, "Zurück in den Einstellungen")
        app.navigationBars.buttons.element(boundBy: 0).tap()

        // 2 — Formatiert schreiben.
        warten(app.buttons["schreiben"], 10, "Das Postfach")
        app.buttons["schreiben"].tap()
        warten(app.textFields["an"], 20, "Die Schreibmaske")
        eintippen(app.textFields["an"], "original@localhost", app)
        eintippen(app.textFields["betreffFeld"], Self.betreff, app)
        let text = app.textViews["text"]
        fokussieren(text)
        warten(app.buttons["fett"], 10, "Die Leiste über der Tastatur")
        app.buttons["fett"].tap()
        text.typeText("Formatiert")
        app.buttons["fett"].tap()
        text.typeText(" vom iPhone, mit Umlauten: äöü ß.\n")
        app.buttons["aufzaehlung"].tap()
        text.typeText("erster Punkt\nzweiter Punkt\n")
        app.buttons["nummeriert"].tap()
        text.typeText("Schritt eins\nSchritt zwei\n\n")
        text.typeText("Mehr dazu: ")
        app.buttons["verweis"].tap()
        // Ein Feld im Alert trägt die Kennung aus SwiftUI nicht.
        let ziel = app.alerts.textFields.firstMatch
        warten(ziel, 10, "Das Linkfeld")
        ziel.typeText("rustymail.example")
        bild("15-link-eingabe", app)
        app.alerts.buttons["Setzen"].firstMatch.tap()
        text.typeText(" Ende.\n")
        // Ein Bild über die Zwischenablage.
        UIPasteboard.general.image = Self.testbild()
        einfuegen(text, app)
        sleep(1)
        let wert = text.value as? String ?? ""
        XCTAssertTrue(wert.hasPrefix("Formatiert vom iPhone, mit Umlauten: äöü ß."), "Getippt: \(wert)")
        XCTAssertTrue(wert.contains("zweiter Punkt"), "Liste fehlt: \(wert)")
        XCTAssertTrue(wert.contains("\u{FFFC}"), "Bild fehlt: \(wert)")
        bild("13-schreiben-formatiert", app)

        // Auswahl: das erste Wort, die Leiste zeigt „fett“.
        text.typeKey(.upArrow, modifierFlags: .command)
        text.typeKey(.rightArrow, modifierFlags: [.shift, .option])
        sleep(1)
        bild("14-auswahl", app)
        XCTAssertEqual(app.buttons["fett"].value as? String, "an", "Die Auswahl ist nicht fett")

        app.buttons["senden"].tap()
        let quittung = app.staticTexts["leistenText"]
        warten(quittung, 60, "Die Quittung")
        XCTAssertEqual(quittung.label, "Gesendet.")

        // 3 — Die Mail kommt an; die Antwort zitiert formatiert.
        let mail = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", Self.betreff)).firstMatch
        for _ in 0..<12 where !mail.waitForExistence(timeout: 5) {
            app.collectionViews.firstMatch.swipeDown()
        }
        warten(mail, 10, "Die gesendete Mail im Posteingang")
        // Der erste Tipp öffnet sie, auch neben dem kurzen Betreff (#1875).
        let zeile = mail
        zeile.tap()
        warten(app.buttons["antworten"], 30, "Das Gespräch")
        sleep(1)
        bild("16-gelesen", app)
        app.buttons["antworten"].tap()
        warten(app.textViews["text"], 20, "Die Antwort")
        sleep(2)
        bild("17-antwort-zitat", app)
        app.buttons["schliessen"].tap()

        // 4 — Dunkel.
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["einstellungen"], 10, "Das Postfach")
        app.buttons["einstellungen"].tap()
        app.buttons["Dunkel"].tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["einstellungen"], 10, "Die Liste")
        for _ in 0..<25 where !(zeile.exists && zeile.isHittable) {
            app.collectionViews.firstMatch.swipeUp()
        }
        zeile.tap()
        warten(app.buttons["antworten"], 30, "Das Gespräch")
        app.buttons["antworten"].tap()
        let antwort = app.textViews["text"]
        warten(antwort, 20, "Die Antwort")
        fokussieren(antwort)
        app.buttons["fett"].tap()
        antwort.typeText("Danke!")
        sleep(1)
        bild("18-antwort-dunkel", app)
    }

    /// 5000 Wörter einfügen, dann tippen: Wie lange vom Tastendruck bis zum
    /// nächsten Bild? Die App misst selbst (`-rm-messen`) und zeigt die Zahlen.
    @MainActor
    func test2Messen() throws {
        let app = XCUIApplication()
        app.launchArguments = ["-rm-frisch", "-rm-messen"]
        app.launchEnvironment["RUSTYMAIL_UI_TEST"] = "1"
        app.launch()
        try einrichten(app)
        app.buttons["schreiben"].tap()
        let text = app.textViews["text"]
        warten(text, 20, "Die Schreibmaske")
        fokussieren(text)
        UIPasteboard.general.string = Self.woerter(5000)
        einfuegen(text, app)
        let messung = app.staticTexts["messung"]
        sleep(3)
        // Ans Ende und weiterschreiben.
        text.typeText("\n")
        let zeichen = "Jetzt tippe ich weiter, ganz normal, mit Umlauten äöü und ß am Ende!"
        text.typeText(zeichen)
        sleep(1)
        let wert = text.value as? String ?? ""
        XCTAssertTrue(wert.hasSuffix(zeichen), "Ende: \(wert.suffix(80))")
        XCTAssertGreaterThan(wert.split(whereSeparator: { $0 == " " || $0 == "\n" }).count, 5000)
        bild("20-5000-woerter", app)
        let anhang = XCTAttachment(string: messung.label)
        anhang.name = "20-messung.txt"
        anhang.lifetime = .keepAlways
        add(anhang)
        XCTAssertTrue(messung.label.hasPrefix("Anschläge"), "Keine Messung: \(messung.label)")
    }

    /// Die Maske auf einem schmalen Telefon (iPhone SE): Leiste rollt, Text bleibt sichtbar.
    @MainActor
    func test3Schmal() throws {
        let app = try einrichten(frischStarten())
        app.buttons["schreiben"].tap()
        let text = app.textViews["text"]
        warten(text, 20, "Die Schreibmaske")
        eintippen(app.textFields["betreffFeld"], "Schmal", app)
        fokussieren(text)
        app.buttons["nummeriert"].tap()
        text.typeText("eins\nzwei\n")
        app.buttons["einruecken"].tap()
        text.typeText("eingerückt")
        sleep(1)
        bild("21-schmal-schreiben", app)
        app.otherElements["werkzeugleiste"].swipeLeft()
        sleep(1)
        bild("22-schmal-leiste-gerollt", app)
    }

    /// The link dialog comes with an address filled in (#11977): the one the
    /// selection names, or without a selection the copied one.
    @MainActor
    func test4LinkSuggestion() throws {
        let app = try einrichten(frischStarten())
        app.buttons["schreiben"].tap()
        let text = app.textViews["text"]
        warten(text, 20, "Die Schreibmaske")
        fokussieren(text)
        text.typeText("www.beispiel.example")
        text.typeKey(.leftArrow, modifierFlags: [.shift, .command])
        app.buttons["verweis"].tap()
        let target = app.alerts.textFields.firstMatch
        warten(target, 10, "Das Linkfeld")
        XCTAssertEqual(target.value as? String, "https://www.beispiel.example")
        XCTAssertFalse(app.alerts.buttons["Link entfernen"].exists, "Es gibt noch keinen Link")
        bild("23-link-aus-auswahl", app)
        app.alerts.buttons["Setzen"].firstMatch.tap()

        // Copied in the app itself: what the test runner puts into the clipboard
        // does not always arrive in the app.
        text.typeKey(.rightArrow, modifierFlags: .command)
        text.typeText("\nanna@beispiel.example")
        text.typeKey(.leftArrow, modifierFlags: [.shift, .command])
        text.typeKey("x", modifierFlags: .command)
        XCTAssertFalse((text.value as? String)?.contains("anna@") == true, "Nicht ausgeschnitten: \(text.value ?? "")")
        app.buttons["verweis"].tap()
        warten(target, 10, "Das Linkfeld")
        XCTAssertEqual(target.value as? String, "mailto:anna@beispiel.example")
        bild("24-link-aus-ablage", app)
        app.alerts.buttons["Setzen"].firstMatch.tap()
        XCTAssertTrue((text.value as? String)?.contains("anna@beispiel.example") == true, "\(text.value ?? "")")
        bild("25-links-gesetzt", app)
    }

    // MARK: Helfer

    @MainActor
    @discardableResult
    private func einrichten(_ app: XCUIApplication) throws -> XCUIApplication {
        let passwort = try testpasswort()
        greenmailEintragen(app, passwort: passwort)
        anlegen(app)
        warten(app.buttons["schreiben"], 60, "Das Postfach")
        return app
    }

    /// Einfügen mit ⌘V — derselbe `paste(_:)`-Weg wie über das Menü. Fragt
    /// iOS nach der Erlaubnis, aus einer anderen App einzufügen, wird sie erteilt.
    @MainActor
    private func einfuegen(_ feld: XCUIElement, _ app: XCUIApplication) {
        fokussieren(feld)
        feld.typeKey("v", modifierFlags: .command)
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        for name in ["Einfügen erlauben", "Allow Paste"] {
            let knopf = springboard.buttons[name]
            if knopf.waitForExistence(timeout: 2) {
                knopf.tap()
                break
            }
        }
    }

    /// Tippt, bis das Feld die Tastatur hat: Ein Blatt, das noch einfährt,
    /// schluckt den ersten Tipp.
    @MainActor
    private func fokussieren(_ feld: XCUIElement) {
        for _ in 0..<4 {
            if (feld.value(forKey: "hasKeyboardFocus") as? Bool) == true { return }
            feld.tap()
            sleep(1)
        }
        XCTAssertEqual(feld.value(forKey: "hasKeyboardFocus") as? Bool, true, "\(feld.identifier) bekommt keinen Fokus")
    }

    static func testbild() -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: 240, height: 120), format: format).image { ctx in
            UIColor.systemTeal.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: 240, height: 120))
            UIColor.white.setFill()
            ctx.fill(CGRect(x: 20, y: 20, width: 80, height: 80))
            ("RustyMail" as NSString).draw(at: CGPoint(x: 112, y: 48), withAttributes: [.font: UIFont.boldSystemFont(ofSize: 20), .foregroundColor: UIColor.white])
        }
    }

    /// Absätze zu 64 Wörtern, mit Umlauten.
    static func woerter(_ anzahl: Int) -> String {
        let vorrat = ["Mail", "Kern", "Fläche", "schreiben", "Größe", "über", "Absatz", "Liste", "Zitat", "lesen", "Grüße", "Text"]
        var aus = ""
        for i in 0..<anzahl {
            aus += vorrat[i % vorrat.count]
            aus += (i + 1) % 64 == 0 ? "\n" : " "
        }
        return aus
    }
}
