import XCTest

/// A tap on the circle chooses, a tap beside it opens, a long press shows the
/// menu (#12058). Against GreenMail with the mails of
/// `docs/empty_trash_testpost.py`, IMAPS on 19993 and SMTPS on 19465.
final class SelectionTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    @MainActor
    func test1Circle() throws {
        let app = frischStarten()
        // GreenMail takes the address as the password; another one per run needs no cleaning up.
        let address = try testpasswort()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address, imapPort: "19993", smtpPort: "19465"), passwort: address)
        anlegen(app)
        warten(cell("Lena Sommer", app), 90, "Die Post")
        sleep(4)
        bild("01-liste", app)

        // The first circle begins choosing, with this mail and without opening it.
        let circle = cell("Lena Sommer", app).buttons["kreis"]
        XCTAssertEqual(circle.label, "Auswählen")
        XCTAssertEqual(circle.value as? String, "Lena Sommer")
        circle.tap()
        title("1 ausgewählt", app)
        XCTAssertTrue(app.buttons["auswahlFertig"].exists)
        XCTAssertTrue(app.buttons["auswahlArchivieren"].isEnabled)
        XCTAssertTrue(row("Lena Sommer", app).isSelected)
        XCTAssertFalse(row("Jonas Weber", app).isSelected)
        sleep(1)
        bild("02-eine-gewaehlt", app)

        // The second circle, then a row beside its circle, on and off again.
        tapCircle("Jonas Weber", app)
        title("2 ausgewählt", app)
        sleep(1)
        bild("03-zwei-gewaehlt", app)
        tapText("Mira Kaya", app)
        title("3 ausgewählt", app)
        tapText("Mira Kaya", app)
        title("2 ausgewählt", app)

        // Without the last one there is nothing left to choose for.
        tapCircle("Jonas Weber", app)
        title("1 ausgewählt", app)
        tapCircle("Lena Sommer", app)
        warten(app.buttons["schreiben"], 5, "Das Postfach ohne Auswahl")
        XCTAssertFalse(app.buttons["auswahlFertig"].exists)

        // Beside the circle a mail opens as before.
        tapText("Jonas Weber", app)
        warten(app.descendants(matching: .any)["tag"].firstMatch, 30, "Das Gespräch")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        warten(app.buttons["schreiben"], 10, "Das Postfach")

        // A long press shows the menu, on the text as on the circle.
        for (name, dx) in [("04-kontextmenue", 200.0), ("05-kontextmenue-kreis", 34.0)] {
            spot("Jonas Weber", dx, app).press(forDuration: 1.2)
            warten(app.buttons["Allen antworten"], 10, "Das Kontextmenü")
            sleep(1)
            bild(name, app)
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.92, dy: 0.92)).tap()
            sleep(1)
            warten(app.buttons["schreiben"], 10, "Das Postfach ohne Kontextmenü")
            XCTAssertFalse(app.buttons["auswahlFertig"].exists, "The long press chose the mail")
        }

        // “Auswählen” above still begins with nothing chosen.
        app.buttons["auswaehlen"].tap()
        warten(app.buttons["auswahlFertig"], 5, "Die Auswahl")
        XCTAssertFalse(app.buttons["auswahlArchivieren"].isEnabled)
        app.buttons["auswahlFertig"].tap()

        for (scheme, name) in [("Bienenstock", "06-dunkel-bienenstock"), ("Standard", "07-dunkel-standard")] {
            app.buttons["einstellungen"].tap()
            warten(app.buttons["Dunkel"], 10, "Hell oder dunkel")
            app.buttons["Dunkel"].tap()
            warten(app.buttons[scheme], 5, "Das Farbschema")
            app.buttons[scheme].tap()
            sleep(1)
            app.navigationBars.buttons.element(boundBy: 0).tap()
            warten(app.buttons["schreiben"], 10, "Das Postfach")
            cell("Lena Sommer", app).buttons["kreis"].tap()
            title("1 ausgewählt", app)
            sleep(1)
            bild(name, app)
            app.buttons["auswahlFertig"].tap()
        }

        // The bar acts on what the circles chose.
        cell("Lena Sommer", app).buttons["kreis"].tap()
        tapCircle("Mira Kaya", app)
        title("2 ausgewählt", app)
        app.buttons["auswahlLoeschen"].tap()
        warten(app.buttons["schreiben"], 5, "Das Postfach ohne Auswahl")
        sleep(3)
        XCTAssertFalse(cell("Lena Sommer", app).exists)
        XCTAssertFalse(cell("Mira Kaya", app).exists)
        XCTAssertTrue(cell("Jonas Weber", app).exists)
        bild("08-geloescht", app)
    }

    @MainActor
    private func cell(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.cells.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    @MainActor
    private func row(_ part: String, _ app: XCUIApplication) -> XCUIElement {
        app.collectionViews.buttons.matching(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    @MainActor
    private func title(_ text: String, _ app: XCUIApplication) {
        warten(app.navigationBars[text], 5, "„\(text)“")
    }

    /// A place in the row of a mail, in points from its left edge.
    @MainActor
    private func spot(_ part: String, _ dx: CGFloat, _ app: XCUIApplication) -> XCUICoordinate {
        cell(part, app).coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: dx, dy: 30))
    }

    /// Where the circle is; while choosing it is no button of its own.
    @MainActor
    private func tapCircle(_ part: String, _ app: XCUIApplication) {
        spot(part, 40, app).tap()
    }

    @MainActor
    private func tapText(_ part: String, _ app: XCUIApplication) {
        spot(part, 200, app).tap()
    }
}
