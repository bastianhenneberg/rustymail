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
            $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .inbox, "INBOX")]
            $0.zeilenJeOrdner["k/INBOX"] = [zeile("1", ungelesen: true), zeile("2", ungelesen: true), zeile("3")]
            $0.nachrichtenJeGespraech["2"] = [nachricht("alt"), nachricht("neu")]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.label })
        await modell.laden()
        return modell
    }

    @Test func readForSeveralAtOnce() async {
        let modell = await inbox()
        await modell.markRead(["1", "2"], read: true)
        #expect(modell.zeilen.map(\.unread) == [false, false, false])
        #expect(await attrappe.aufrufe.filter { $0.hasPrefix("gelesenSetzen") } == ["gelesenSetzen:true", "gelesenSetzen:true"])
    }

    @Test func flagForSeveralAtOnce() async {
        let modell = await inbox()
        await modell.flag(["2", "3"], flagged: true)
        #expect(modell.zeilen.map(\.flagged) == [false, true, true])
        #expect(await attrappe.aufrufe.filter { $0.hasPrefix("markieren") }.count == 2)
    }

    /// The rows came back for a moment and left again: the list jumped twice (#11980).
    @Test func aSyncWhileRowsAreLeavingDoesNotBringThemBack() async {
        let modell = await inbox()
        await attrappe.aendern { $0.moveHolds = true }
        let move = Task { await modell.wegraeumen(["1", "2"], nach: .papierkorb) }
        while await !attrappe.holdsMove { await Task.yield() }
        await modell.verarbeiten(.syncFinished(accountId: "k", folderId: "k/INBOX", newOnes: 0, changed: true))
        #expect(modell.zeilen.map(\.threadId) == ["3"])
        await modell.verarbeiten(.rowsChanged(folderId: "k/INBOX", rows: [zeile("1")]))
        #expect(modell.zeilen.map(\.threadId) == ["3"])
        await attrappe.releaseMove()
        await move.value
        #expect(modell.zeilen.map(\.threadId) == ["3"])
    }

    /// Which row the list holds on to, and where (#11980).
    @Test func theFirstRowThatStaysKeepsItsPlace() throws {
        let standing = ListAnchor.Standing(
            order: ["1", "2", "3", "4", "5", "6"], inSight: [("2", 90), ("3", 150), ("4", 210)]
        )
        let below = try #require(standing.hold(["1", "3", "4"], edge: 100))
        #expect(below == ("3", 150))
        // Nothing in sight stays: the next one takes the top edge.
        let next = try #require(standing.hold(["1", "6"], edge: 100))
        #expect(next == ("6", 100))
        #expect(standing.hold(["1"], edge: 100) == nil)
    }

    /// The screen hears of it while the old rows still stand, and only when the rows are others.
    @Test func theScreenIsToldBeforeRowsLeave() async {
        let modell = await inbox()
        var told: [[String]] = []
        modell.rowsWillChange = { [weak modell] old, new in
            #expect(modell?.zeilen.map(\.threadId) == old)
            told.append(new)
        }
        await modell.flag(["1"], flagged: true)
        #expect(told.isEmpty)
        await modell.wegraeumen(["1", "2"], nach: .papierkorb)
        #expect(told == [["3"]])
    }

    /// What the core could not move is in the list again.
    @Test func rowsThatCouldNotLeaveComeBack() async {
        let modell = await inbox()
        await attrappe.aendern { $0.fehler["wegraeumen:trash"] = .Unreachable(reason: "offline") }
        await modell.wegraeumen(["1", "2"], nach: .papierkorb)
        #expect(modell.zeilen.map(\.threadId) == ["1", "2", "3"])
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
            $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .inbox, "INBOX"), ordner("k/INBOX/Junk", .other, "INBOX/Junk")]
        }
        let modell = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.label })
        await modell.laden()
        #expect(modell.spamFolder?.id == "k/INBOX/Junk")
        await modell.ordnerWaehlen("k/INBOX/Junk")
        #expect(modell.spamFolder == nil)
        await attrappe.aendern { $0.ordnerJeKonto["k"] = [ordner("k/INBOX", .inbox, "INBOX")] }
        let ohne = PostfachModell(quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.label })
        await ohne.laden()
        #expect(ohne.spamFolder == nil)
    }

    /// Subfolders directly below their parent, one level in; the parent
    /// comes from the core, a missing one leaves the folder on top.
    @Test func foldersFollowTheirParent() {
        func folder(_ id: String, _ parent: String?) -> FolderInfo {
            FolderInfo(id: id, path: id, label: id, role: .other, total: 0, unread: 0, parentId: parent)
        }
        let tree = folderTree([folder("A", nil), folder("B", nil), folder("A1", "A"), folder("B1", "B"), folder("A1x", "A1"), folder("Waise", "fehlt")])
        #expect(tree.map(\.folder.id) == ["A", "A1", "A1x", "B", "B1", "Waise"])
        #expect(tree.map(\.level) == [0, 1, 2, 0, 1, 0])
    }

    /// “2024” alone does not say of what (#12045); a menu cannot indent, so it names the path.
    @Test func moveToNamesWhatAFolderSitsIn() {
        func folder(_ id: String, _ role: FolderRole, _ parent: String? = nil) -> FolderInfo {
            FolderInfo(id: id, path: id, label: id, role: role, total: 0, unread: 0, parentId: parent)
        }
        let folders = sortiert([
            folder("2024", .other, "Archiv"), folder("Kunden", .other), folder("Entwürfe", .drafts),
            folder("Archiv", .archive), folder("2023", .other, "Archiv"), folder("INBOX", .inbox)
        ])
        #expect(filingPlaces(folders, from: "INBOX").map(\.path) == ["Archiv", "Archiv / 2023", "Archiv / 2024", "Kunden"])
        // Out of the archive: no target itself, its years still say where they are.
        #expect(filingPlaces(folders, from: "Archiv").map(\.path) == ["INBOX", "Archiv / 2023", "Archiv / 2024", "Kunden"])
    }

    /// A tap on a circle begins choosing, taking the last one back ends it (#12058).
    @Test func choosingBeginsAndEndsWithTheRows() {
        var selection = RowSelection()
        selection.toggle("1")
        #expect(selection == RowSelection(active: true, ids: ["1"]))
        selection.toggle("2")
        selection.toggle("1")
        #expect(selection == RowSelection(active: true, ids: ["2"]))
        selection.toggle("2")
        #expect(selection == RowSelection())
        // “Auswählen” begins without a row.
        selection.active = true
        selection.toggle("3")
        #expect(selection == RowSelection(active: true, ids: ["3"]))
    }

    @Test func titleSaysHowManyAreChosen() {
        #expect(selectionTitle(0) == "Auswählen")
        #expect(selectionTitle(3) == "3 ausgewählt")
    }
}
