import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@MainActor
@Suite("Attachments")
struct AttachmentTests {
    let attrappe = Attrappe()

    private func newMail() async -> SchreibenModell {
        await attrappe.aendern {
            $0.vorlage = ComposeTemplate(accountId: "k", kind: .new, draftId: "e1", signature: nil, htmlSignature: false, formatted: false, referenceLocalId: nil,
                                        to: [], cc: [], subject: "", quote: nil, attachments: [])
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .vorlage(kontoId: "k", art: .new, bezugNachrichtId: nil))
        await modell.laden()
        return modell
    }

    private func file(_ name: String, _ text: String) throws -> URL {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appending(path: name)
        try Data(text.utf8).write(to: url)
        return url
    }

    /// The core attaches only to a saved draft: an untouched new mail is saved first.
    @Test func attachingSavesTheDraftFirst() async throws {
        let modell = await newMail()
        await modell.attach([try file("rechnung.pdf", "%PDF")])
        #expect(await attrappe.aufrufe.suffix(2) == ["entwurfSpeichern", "entwurfAnhaengen"])
        let sent = await attrappe.attached
        #expect(sent.first?.first?.fileName == "rechnung.pdf")
        #expect(sent.first?.first?.mediaType == "application/pdf")
        #expect(modell.attachments.map(\.fileName) == ["rechnung.pdf"])
    }

    @Test func removingTakesItOff() async throws {
        let modell = await newMail()
        await modell.attach([try file("a.txt", "a"), try file("b.txt", "b")])
        await modell.removeAttachment(modell.attachments[0].id)
        #expect(modell.attachments.map(\.fileName) == ["b.txt"])
    }

    /// Over the limit the core refuses; the mask says so and keeps what it had.
    @Test func aRefusalIsShown() async throws {
        await attrappe.aendern { $0.fehler["entwurfAnhaengen"] = .InvalidInput(reason: "Zu gross.") }
        let modell = await newMail()
        await modell.attach([try file("gross.bin", "x")])
        #expect(modell.attachments.isEmpty)
        #expect(modell.meldung?.hasPrefix("Nicht angehängt:") == true)
    }

    /// #12060: above unless chosen otherwise; the choice survives a restart.
    @Test func thePlaceSurvivesARestart() {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        #expect(ReadingPreferences(folder: folder).attachments == .above)
        ReadingPreferences(folder: folder).set(AttachmentPlace.below)
        #expect(ReadingPreferences(folder: folder).attachments == .below)
    }

    /// Counter-check: an unknown word (a later version's) is above.
    @Test func anUnknownPlaceIsAbove() throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try Data("sideways\n".utf8).write(to: folder.appending(path: "attachment_place"))
        #expect(ReadingPreferences(folder: folder).attachments == .above)
    }

    @Test func fileNamesFromAMailAreMadeHarmless() {
        #expect(safeFileName("../../etc/passwd") == "passwd")
        #expect(safeFileName(".versteckt") == "versteckt")
        #expect(safeFileName("") == "Anhang")
        #expect(safeFileName("Rechnung März.pdf") == "Rechnung März.pdf")
    }

    @Test func anOpenedAttachmentLandsInAFileOfItsOwn() throws {
        let url = try AttachmentFile.write(AttachmentContent(fileName: "../x.pdf", mediaType: "application/pdf", content: Data("%PDF".utf8)))
        #expect(url.lastPathComponent == "x.pdf")
        #expect(try Data(contentsOf: url) == Data("%PDF".utf8))
    }
}
