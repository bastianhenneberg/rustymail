import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// "Alle · Privat · Geschäftlich" in the mailbox (#12120), as on Android.
@MainActor
@Suite("Area filter")
struct AreaFilterTests {
    let attrappe = Attrappe()

    private nonisolated static func business(_ id: String) -> AccountInfo {
        var account = konto(id)
        account.area = .business
        return account
    }

    private func mailbox(
        _ accounts: [AccountInfo] = [konto("home"), business("work"), konto("club")],
        area: AreaFilter = .all,
        remember: @escaping (AreaFilter) -> Void = { _ in }
    ) async -> PostfachModell {
        await attrappe.aendern {
            $0.kontenListe = accounts
            for account in accounts {
                $0.ordnerJeKonto[account.id] = [ordner("\(account.id)/INBOX", .inbox, "INBOX")]
                $0.zeilenJeOrdner["\(account.id)/INBOX"] = [zeile("mail of \(account.id)")]
            }
        }
        let modell = PostfachModell(
            quelle: FesteQuelle(attrappe: attrappe), anzeigename: { $0.label }, area: area, rememberArea: remember
        )
        await modell.laden()
        return modell
    }

    private func expectOpen(_ accountId: String, _ modell: PostfachModell) {
        #expect(modell.kontoId == accountId)
        #expect(modell.ordnerId == "\(accountId)/INBOX")
        #expect(modell.zeilen.map(\.threadId) == ["mail of \(accountId)"])
    }

    private func folder() -> URL {
        URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
    }

    @Test func theChoiceSurvivesARestart() {
        let folder = folder()
        #expect(AreaFilterChoice(folder: folder).filter == .all)
        for choice in AreaFilter.allCases.reversed() {
            AreaFilterChoice(folder: folder).set(choice)
            #expect(AreaFilterChoice(folder: folder).filter == choice)
        }
    }

    /// Counter-check: nothing may vanish because of a word nobody knows.
    @Test func anUnknownWordShowsEverything() throws {
        let folder = folder()
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try Data("sideways\n".utf8).write(to: folder.appending(path: "area"))
        #expect(AreaFilterChoice(folder: folder).filter == .all)
    }

    /// The desktop and Android read and write the same words.
    @Test func theWordsAreThoseOfTheDesktop() {
        #expect(AreaFilter.allCases.map(\.rawValue) == ["all", "private", "business"])
    }

    @Test func onlyTheAccountsOfTheAreaAreListed() async {
        var remembered: [AreaFilter] = []
        let modell = await mailbox { remembered.append($0) }
        #expect(modell.shownAccounts.map(\.id) == ["home", "work", "club"])
        await modell.chooseArea(.business)
        #expect(modell.shownAccounts.map(\.id) == ["work"])
        await modell.chooseArea(.private)
        #expect(modell.shownAccounts.map(\.id) == ["home", "club"])
        #expect(remembered == [.business, .private])
    }

    @Test func aHiddenAccountGivesWayToTheFirstOneShown() async {
        let modell = await mailbox()
        expectOpen("home", modell)
        await modell.chooseArea(.business)
        expectOpen("work", modell)
    }

    @Test func anAccountOfTheAreaStaysOpen() async {
        let modell = await mailbox()
        await modell.kontoWaehlen("club")
        await modell.chooseArea(.private)
        expectOpen("club", modell)
        await modell.chooseArea(.all)
        expectOpen("club", modell)
    }

    @Test func theAreaChosenLastAppliesFromTheStart() async {
        let modell = await mailbox(area: .business)
        #expect(modell.area == .business)
        expectOpen("work", modell)
    }

    @Test func withoutAnAccountInTheAreaTheListIsEmptyAndAllBringsItBack() async {
        let modell = await mailbox([konto("home")])
        await modell.filtern(.unread)
        await modell.chooseArea(.business)
        #expect(modell.noAccountInArea)
        #expect(modell.ordnerId == nil)
        #expect(modell.ordner.isEmpty && modell.zeilen.isEmpty)
        #expect(!modell.laedt)
        // No chip of a filter above a list that is not there.
        #expect(modell.listeInVorgabe)
        // Coming back from the settings changes nothing about it.
        await modell.neuLesen()
        #expect(modell.noAccountInArea)
        await modell.chooseArea(.all)
        #expect(!modell.noAccountInArea)
        expectOpen("home", modell)
    }

    @Test func anAccountMovedToTheOtherAreaGivesWay() async {
        let modell = await mailbox(area: .private)
        expectOpen("home", modell)
        await attrappe.aendern { $0.kontenListe = [Self.business("home"), Self.business("work"), konto("club")] }
        await modell.neuLesen()
        expectOpen("club", modell)
    }
}
