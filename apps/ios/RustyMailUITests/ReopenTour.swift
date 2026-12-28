import XCTest

/// A newsletter with approved images stands there every time it is opened, not
/// only the first (bug #2028). Against GreenMail with the mails of
/// `docs/reopen_testpost.py`, whose image server listens on 19028.
final class ReopenTour: XCTestCase {
    private static let mails = ["Dateien heruntergeladen", "Dateien von Jana", "Rechnung Dezember", "Winterkatalog"]
    private var log = ""

    override func setUp() {
        continueAfterFailure = true
    }

    @MainActor
    func test1Light() throws { try tour(dark: false) }

    @MainActor
    func test2Dark() throws { try tour(dark: true) }

    @MainActor
    private func tour(dark: Bool) throws {
        let app = frischStarten()
        let address = try testpasswort()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address), passwort: address)
        anlegen(app)
        warten(app.buttons["einstellungen"], 90, "Das Postfach")
        let mode = dark ? "dunkel" : "hell"
        let appearance = dark ? "Dunkel" : "Hell"
        app.buttons["einstellungen"].tap()
        warten(app.buttons[appearance], 10, "„\(appearance)“")
        app.buttons[appearance].tap()
        app.navigationBars.buttons.firstMatch.tap()
        for (number, subject) in Self.mails.enumerated() {
            let row = app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", subject)).firstMatch
            warten(row, 90, subject)
            row.tap()
            warten(app.buttons["bilderLaden"], 30, "„Bilder laden“")
            sleep(1)
            look("\(number + 1)0-\(mode)-gesperrt", app, standing: false)
            app.buttons["viewOptions"].tap()
            warten(app.buttons["bilderImmer"], 10, "„Immer von … laden“")
            // The panel still moves while the sheet below it grows.
            sleep(1)
            app.buttons["bilderImmer"].tap()
            warten(app.buttons["bilderNichtMehr"], 10, "Die Freigabe")
            sleep(3)
            look("\(number + 1)2-\(mode)-immer", app)
            for time in 2...3 {
                app.navigationBars.buttons.firstMatch.tap()
                warten(row, 10, subject)
                row.tap()
                let start = Date.now
                for second in [2, 7, 15, 16, 17, 18, 20] {
                    Thread.sleep(until: start.addingTimeInterval(Double(second)))
                    look("\(number + 1)\(time + 1)-\(mode)-oeffnen\(time)-\(second)s", app, standing: second > 2)
                }
            }
            // In and out again before the mail has loaded.
            for _ in 1...6 {
                app.navigationBars.buttons.firstMatch.tap()
                warten(row, 10, subject)
                row.tap()
            }
            sleep(6)
            look("\(number + 1)5-\(mode)-schnell", app)
            XCUIDevice.shared.press(.home)
            sleep(8)
            app.activate()
            sleep(4)
            look("\(number + 1)6-\(mode)-hintergrund", app)
            app.navigationBars.buttons.firstMatch.tap()
            warten(row, 10, subject)
            row.tap()
            sleep(6)
            look("\(number + 1)7-\(mode)-danach", app)
            app.navigationBars.buttons.firstMatch.tap()
        }
        app.terminate()
        app.launchArguments = []
        app.launch()
        for (number, subject) in Self.mails.enumerated() {
            let row = app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS %@", subject)).firstMatch
            warten(row, 60, subject)
            row.tap()
            sleep(6)
            look("\(number + 1)8-\(mode)-neustart", app)
            app.navigationBars.buttons.firstMatch.tap()
        }
        let text = XCTAttachment(string: log)
        text.name = "00-\(mode)-protokoll.txt"
        text.lifetime = .keepAlways
        add(text)
    }

    /// The picture, and where the header and the mail stand.
    @MainActor
    private func look(_ name: String, _ app: XCUIApplication, standing: Bool = true) {
        bild(name, app)
        let web = app.webViews.firstMatch
        let subject = app.staticTexts["betreff"]
        let line = "\(name): web \(web.exists ? "\(web.frame)" : "-") betreff \(subject.exists ? "\(subject.frame)" : "-")\n"
        log += line
        print("REOPEN \(line)")
        // The first two seconds belong to WebKit starting under the test.
        if standing { XCTAssertGreaterThan(web.frame.height, 300, "\(name): the mail is gone") }
    }
}
