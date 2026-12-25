import XCTest

/// Several conversations leave the list at once (#11980): the first row in
/// sight that stays keeps its place. Against GreenMail with the 99 mails of
/// `docs/list_position_testpost.py`, IMAPS on 14993 and SMTPS on 14465.
final class ListPositionTour: XCTestCase {
    override func setUp() {
        continueAfterFailure = true
    }

    @MainActor
    func test1TheListStaysPut() throws {
        let app = frischStarten()
        // GreenMail takes the address as the password; another one per run needs no cleaning up.
        let address = try testpasswort()
        greenmailEintragen(app, konto: Testkonto(adresse: address, benutzer: address, imapPort: "14993", smtpPort: "14465"), passwort: address)
        anlegen(app)
        warten(app.collectionViews.cells.containing(NSPredicate(format: "label CONTAINS 'Mail 01'")).firstMatch, 90, "Die Post")
        sleep(5)

        // Two above the visible part, three in sight; once with the row at the
        // top edge among them, once without.
        try remove("160-oberste", app) { [$0[0], $0[1], $0[3]] }
        try remove("161-mitte", app) { [$0[3], $0[4], $0[5]] }
        // All one sees, and what is right above it.
        try remove("162-alles", app) { $0 }
    }

    /// Scrolls down, chooses and deletes; then the first row that stays must stand where it stood.
    @MainActor
    private func remove(_ name: String, _ app: XCUIApplication, choose: ([Int]) -> [Int]) throws {
        drag(app, from: 0.8, to: 0.3)
        app.buttons["auswaehlen"].tap()
        sleep(1)
        let above = Array(try inSight(app).map(\.mail).dropFirst(1).prefix(2))
        try tap(above, app)
        drag(app, from: 0.8, to: 0.3)
        drag(app, from: 0.8, to: 0.35)
        let choice = try inSight(app).map(\.mail)
        guard choice.count > 6 else {
            log(name, "only \(choice) in sight\n" + app.debugDescription)
            return XCTFail("\(name): too few rows in sight")
        }
        let chosen = choose(choice)
        try tap(chosen, app)
        let before = try inSight(app)
        bild("\(name)-1-vorher", app)
        app.buttons["auswahlLoeschen"].tap()
        let early = try inSight(app)
        sleep(1)
        let after = try inSight(app)
        bild("\(name)-2-direkt", app)
        sleep(8)
        let synced = try inSight(app)
        bild("\(name)-3-abgleich", app)
        let lines = [("before", before), ("early", early), ("after", after), ("synced", synced)].map { when, rows in
            "\(when) " + rows.map { "\($0.mail)@\(Int($0.top))" }.joined(separator: " ")
        }
        log(name, "above \(above) chosen \(chosen)\n" + lines.joined(separator: "\n") + "\n")
        let gone = Set(above + chosen)
        guard let stays = before.first(where: { !gone.contains($0.mail) }) else {
            // Nothing in sight stays: the next one further down is on top.
            let next = try XCTUnwrap(before.map(\.mail).max()) + 1
            XCTAssertEqual(after.first?.mail, next, "\(name): first row")
            XCTAssertEqual(synced.first?.mail, next, "\(name): first row after the sync")
            return
        }
        for (when, rows) in [("after", after), ("synced", synced)] {
            let place = rows.first { $0.mail == stays.mail }?.top ?? -1000
            XCTAssertEqual(place, stays.top, accuracy: 2, "\(name) \(when): mail \(stays.mail)")
        }
    }

    /// Which mail stood where, as a text next to the pictures.
    @MainActor
    private func log(_ name: String, _ text: String) {
        let attachment = XCTAttachment(string: text)
        attachment.name = "\(name).txt"
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private struct Row {
        let mail: Int
        let top: CGFloat
        let middle: CGFloat
    }

    /// The mails between the bars, from top to bottom.
    @MainActor
    private func inSight(_ app: XCUIApplication) throws -> [Row] {
        let bar = app.navigationBars.firstMatch.frame.maxY
        // The bar at the bottom reports a frame of its own making; this is where it begins.
        let bottom = app.frame.maxY - 100
        var rows: [Row] = []
        func search(_ element: any XCUIElementSnapshot, cell: CGRect?) {
            let frame = element.elementType == .cell ? element.frame : cell
            if let frame, let range = element.label.range(of: #"Mail \d\d"#, options: .regularExpression),
               let mail = Int(element.label[range].dropFirst(5)) {
                if frame.maxY > bar + 1, frame.minY < bottom, !rows.contains(where: { $0.mail == mail }) {
                    rows.append(Row(mail: mail, top: frame.minY, middle: frame.midY))
                }
                return
            }
            for child in element.children { search(child, cell: frame) }
        }
        search(try app.collectionViews.firstMatch.snapshot(), cell: nil)
        return rows.sorted { $0.top < $1.top }
    }

    @MainActor
    private func tap(_ mails: [Int], _ app: XCUIApplication) throws {
        let bar = app.navigationBars.firstMatch.frame.maxY
        for mail in mails {
            let row = try XCTUnwrap(try inSight(app).first { $0.mail == mail })
            // Half a row at an edge is chosen by the half one sees.
            let y = min(max(row.middle, bar + 8), app.frame.maxY - 106)
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 200, dy: y)).tap()
        }
    }

    /// Slowly, and held at the end: the list does not glide on.
    @MainActor
    private func drag(_ app: XCUIApplication, from: CGFloat, to: CGFloat) {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: from))
        let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: to))
        start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.5)
        sleep(1)
    }
}
