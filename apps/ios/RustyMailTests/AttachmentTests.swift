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
            $0.vorlage = Schreibvorlage(kontoId: "k", art: .neu, entwurfId: "e1", signatur: nil, htmlSignatur: false, formatiert: false, bezugNachrichtId: nil,
                                        an: [], kopie: [], betreff: "", zitat: nil, anhaenge: [])
        }
        let modell = SchreibenModell(quelle: FesteQuelle(attrappe: attrappe), auftrag: .vorlage(kontoId: "k", art: .neu, bezugNachrichtId: nil))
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
        #expect(sent.first?.first?.dateiname == "rechnung.pdf")
        #expect(sent.first?.first?.medientyp == "application/pdf")
        #expect(modell.attachments.map(\.dateiname) == ["rechnung.pdf"])
    }

    @Test func removingTakesItOff() async throws {
        let modell = await newMail()
        await modell.attach([try file("a.txt", "a"), try file("b.txt", "b")])
        await modell.removeAttachment(modell.attachments[0].id)
        #expect(modell.attachments.map(\.dateiname) == ["b.txt"])
    }

    /// Over the limit the core refuses; the mask says so and keeps what it had.
    @Test func aRefusalIsShown() async throws {
        await attrappe.aendern { $0.fehler["entwurfAnhaengen"] = .Eingabe(grund: "Zu gross.") }
        let modell = await newMail()
        await modell.attach([try file("gross.bin", "x")])
        #expect(modell.attachments.isEmpty)
        #expect(modell.meldung?.hasPrefix("Nicht angehängt:") == true)
    }

    @Test func fileNamesFromAMailAreMadeHarmless() {
        #expect(safeFileName("../../etc/passwd") == "passwd")
        #expect(safeFileName(".versteckt") == "versteckt")
        #expect(safeFileName("") == "Anhang")
        #expect(safeFileName("Rechnung März.pdf") == "Rechnung März.pdf")
    }

    @Test func anOpenedAttachmentLandsInAFileOfItsOwn() throws {
        let url = try AttachmentFile.write(Anhanginhalt(dateiname: "../x.pdf", medientyp: "application/pdf", inhalt: Data("%PDF".utf8)))
        #expect(url.lastPathComponent == "x.pdf")
        #expect(try Data(contentsOf: url) == Data("%PDF".utf8))
    }
}
