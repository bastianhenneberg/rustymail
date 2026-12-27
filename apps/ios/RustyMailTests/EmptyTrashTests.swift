import Foundation
@preconcurrency import RustyMailKern
import Testing
@testable import RustyMail

/// „Papierkorb leeren“ (#12027).
@MainActor
struct EmptyTrashTests {
    private let core = Attrappe()
    private let contents = TrashContents(folderId: "k/Trash", count: 3, serverIds: ["7", "8", "9"], uidvalidity: 1)

    private func trash() async -> EmptyTrash {
        let contents = contents
        await core.aendern { $0.trash = contents }
        return EmptyTrash(source: FesteQuelle(attrappe: core))
    }

    @Test func whatWasCountedIsDeletedAndNothingBeforeTheYes() async {
        let trash = await trash()
        await trash.ask("k/Trash") { true }
        #expect(trash.asked == contents)
        #expect(await core.aufrufe == ["trashContents:k/Trash"])
        #expect(await trash.confirm(contents))
        #expect(await core.aufrufe == ["trashContents:k/Trash", "emptyTrash:7,8,9"])
        #expect(trash.message == "Papierkorb geleert.")
        #expect(trash.step == .idle)
    }

    @Test func dismissingOrLeavingAsksNoMore() async {
        let trash = await trash()
        await trash.ask("k/Trash") { true }
        trash.dismiss()
        #expect(trash.asked == nil)
        await trash.ask("k/Trash") { false }
        #expect(trash.asked == nil)
        #expect(trash.message == nil)
    }

    @Test func anEmptyTrashSaysSo() async {
        let trash = await trash()
        await core.aendern { $0.trash.count = 0 }
        await trash.ask("k/Trash") { true }
        #expect(trash.asked == nil)
        #expect(trash.message == "Der Papierkorb ist schon leer.")
    }

    @Test func theOutcomeSaysWhatIsLeftAndWhy() async {
        let trash = await trash()
        await core.aendern { $0.emptied = EmptiedTrash(total: 450, left: 150, reason: "Leitung weg.") }
        _ = await trash.confirm(contents)
        #expect(trash.message == "Papierkorb nicht ganz geleert, noch da: 150 (von 450). Leitung weg.")
        await core.aendern { $0.fehler["trashContents:k/Trash"] = .InvalidInput(reason: "Kein Netz.") }
        await trash.ask("k/Trash") { true }
        #expect(trash.message == "Papierkorb nicht geleert, es wurde nichts gelöscht. Kein Netz.")
    }

    @Test func onlyTheTrashOffersItAndTheUndoOfItGoes() async {
        await core.aendern {
            $0.kontenListe = [konto("k")]
            $0.ordnerJeKonto = ["k": [ordner("k/INBOX", .inbox, "INBOX"), ordner("k/Trash", .other, "Trash")]]
            $0.zeilenJeOrdner = ["k/INBOX": [zeile("a")], "k/Trash": [zeile("b")]]
        }
        let mailbox = PostfachModell(quelle: FesteQuelle(attrappe: core), anzeigename: { $0.label })
        await mailbox.laden()
        await mailbox.ordnerWaehlen("k/INBOX")
        #expect(!mailbox.trashBarVisible)
        await mailbox.ordnerWaehlen("k/Trash")
        #expect(mailbox.trashBarVisible)
        await core.aendern { $0.zeilenJeOrdner["k/Trash"] = [] }
        await mailbox.neuLesen()
        #expect(!mailbox.trashBarVisible)

        let bar = Leiste(quelle: FesteQuelle(attrappe: core))
        let elsewhere = await core.verschiebung
        bar.zeigen(Quittung(text: "weg", verschiebung: elsewhere))
        bar.forgetUndo(from: "k/Trash")
        #expect(bar.eintrag != nil)
        bar.forgetUndo(from: elsewhere.toFolderId)
        #expect(bar.eintrag == nil)
    }
}
