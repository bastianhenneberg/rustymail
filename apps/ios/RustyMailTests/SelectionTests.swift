import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Several conversations at once, and the flags from the list (#11776).
@MainActor
@Suite("Selection")
struct SelectionTests {
    let attrappe = Attrappe()

    private func inbox() async -> PostfachModell {
        await attrappe.aendern {
            $0.kontenListe = [konto("k")]
            $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .eingang, "INBOX")]
            $0.zeilenJeOrdner["k/INBOX"] = [zeile("1", ungelesen: true), zeile("2", ungelesen: true), zeile("3")]
            $0.nachrichtenJeGespraech["2"] = [nachricht("alt"), nachricht("neu")]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.beschriftung })
        await modell.laden()
        return modell
    }

    @Test func readForSeveralAtOnce() async {
        let modell = await inbox()
        await modell.markRead(["1", "2"], read: true)
        #expect(modell.zeilen.map(\.ungelesen) == [false, false, false])
        #expect(await attrappe.aufrufe.filter { $0.hasPrefix("gelesenSetzen") } == ["gelesenSetzen:true", "gelesenSetzen:true"])
    }

    @Test func flagForSeveralAtOnce() async {
        let modell = await inbox()
        await modell.flag(["2", "3"], flagged: true)
        #expect(modell.zeilen.map(\.markiert) == [false, true, true])
        #expect(await attrappe.aufrufe.filter { $0.hasPrefix("markieren") }.count == 2)
    }

    /// From the list, a reply refers to the newest message, as on the desktop.
    @Test func aReplyFromTheListTakesTheNewest() async {
        let modell = await inbox()
        #expect(await modell.replyTarget("2") == "neu")
    }

    /// “Als Spam” goes to the folder the core finds, also by name; in the
    /// spam folder itself there is none.
    @Test func spamFolderComesFromTheCore() async {
        await attrappe.aendern {
            $0.kontenListe = [konto("k")]
            $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .eingang, "INBOX"), ordner("k/INBOX/Junk", .sonstiger, "INBOX/Junk")]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.beschriftung })
        await modell.laden()
        #expect(modell.spamFolder?.id == "k/INBOX/Junk")
        await attrappe.aendern { $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .eingang, "INBOX")] }
        let ohne = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.beschriftung })
        await ohne.laden()
        #expect(ohne.spamFolder == nil)
    }

    /// Subfolders directly below their parent, one level in; the parent
    /// comes from the core, a missing one leaves the folder on top.
    @Test func foldersFollowTheirParent() {
        func folder(_ id: String, _ parent: String?) -> OrdnerAnsicht {
            OrdnerAnsicht(id: id, pfad: id, beschriftung: id, rolle: .sonstiger, gesamt: 0, ungelesen: 0, parentId: parent)
        }
        let tree = folderTree([folder("A", nil), folder("B", nil), folder("A1", "A"), folder("B1", "B"), folder("A1x", "A1"), folder("Waise", "fehlt")])
        #expect(tree.map(\.folder.id) == ["A", "A1", "A1x", "B", "B1", "Waise"])
        #expect(tree.map(\.level) == [0, 1, 2, 0, 1, 0])
    }

    @Test func titleSaysHowManyAreChosen() {
        #expect(selectionTitle(0) == "Auswählen")
        #expect(selectionTitle(3) == "3 ausgewählt")
    }
}
