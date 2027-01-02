import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Konto, Ordner und die Gesprächsliste. Die Liste kommt immer aus dem eigenen
/// Bestand — sofort, ohne Netz —, der Abgleich mit dem Server läuft dahinter
/// und meldet sich über die Ereignisse des Kerns.
///
/// Was mit gewischten Gesprächen geschieht: Die Zeilen gehen sofort, der Kern
/// erledigt den Rest über seine Warteschlange, und die Quittung kommt als
/// „Rückgängig“ in die Leiste.
@MainActor
@Observable
final class PostfachModell {
    /// All of them; the sheet lists `shownAccounts`.
    private(set) var konten: [AccountInfo] = []
    /// "Alle · Privat · Geschäftlich" above the accounts.
    private(set) var area: AreaFilter
    private(set) var kontoId: String?
    private(set) var ordner: [FolderInfo] = []
    private(set) var ordnerId: String?
    private(set) var zeilen: [ThreadSummary] = [] {
        willSet {
            let (old, new) = (zeilen.map(\.threadId), newValue.map(\.threadId))
            if old != new { rowsWillChange?(old, new) }
        }
    }
    /// Called while the screen still shows the old rows, so that it can hold its place.
    @ObservationIgnored var rowsWillChange: ((_ from: [String], _ to: [String]) -> Void)?
    /// Rows on their way out, by folder: The store may still have them, the
    /// list does not show them again (#11980).
    private var leaving: [String: Set<String>] = [:]
    /// Gibt es ältere Zeilen? Dann die Marke für die nächste Seite.
    private(set) var weitereMarke: String?
    /// Gilt, bis ein Ordner gewählt wird.
    private(set) var filter = ListFilter.all
    /// Merkt sich der Kern je Ordner.
    private(set) var sortierung = RustyMailKern.SortOrder.newestFirst
    /// Beim Server können ältere Mails liegen, die diese Liste nicht kennt.
    private(set) var aeltereBeimServer = false
    /// Ältere Mails vom Server: läuft, wartet, scheiterte.
    private(set) var nachschub = Nachschub.wartet
    /// Es kam beim Blättern schon etwas dazu; erst dann ist das Ende eine Zeile wert.
    private(set) var geblaettert = false
    /// Zu welcher Wahl die gezeigten Zeilen gehören: Ist es eine neue, beginnt die Liste oben.
    private(set) var gezeigterStand = 0
    /// Noch nichts zu zeigen.
    private(set) var laedt = true
    /// Ein Abgleich mit dem Server läuft; die Liste steht derweil.
    private(set) var gleichtAb = false
    /// Accounts syncing at the press of their button in the folder sheet.
    private(set) var syncingAccounts: Set<String> = []
    /// Why the last press failed, per account; gone with the next sync that works.
    private(set) var syncFailures: [String: String] = [:]
    /// Etwas für die Leiste, einmal.
    var meldung: String?
    /// A move or delete the server refuses, once for the bar.
    var refusal: Refusal?

    var gewaehlterOrdner: FolderInfo? { ordner.first { $0.id == ordnerId } }
    var istEntwuerfe: Bool { gewaehlterOrdner?.role == .drafts }
    var gewaehltesKonto: AccountInfo? { konten.first { $0.id == kontoId } }
    /// The accounts of the chosen area.
    var shownAccounts: [AccountInfo] { konten.filter(area.shows) }
    /// There are accounts, but none in the chosen area.
    var noAccountInArea: Bool { kontoId == nil && !konten.isEmpty && shownAccounts.isEmpty }
    /// Alles, neueste zuerst: Dann gibt es über die Liste nichts zu sagen.
    var listeInVorgabe: Bool { filter == .all && sortierung == .newestFirst }
    /// Entwürfe sind eine eigene, kurze Liste ohne Filter und Sortierung.
    var listeWaehlbar: Bool { ordnerId != nil && !istEntwuerfe }

    /// „Papierkorb leeren“: the question and how far it is.
    let emptyTrash: EmptyTrash

    private let quelle: any KernQuelle
    /// Sagt der Wache, welcher Ordner auf dem Schirm ist: Er wird im kurzen Takt nachgefragt.
    private let zeigen: (String, String?) -> Void
    /// Wohin eine Quittung geht — die Leiste.
    private let melden: (Quittung) -> Void
    /// Wie ein Ordner heisst — der Kern nennt Systemordner einheitlich.
    private let anzeigename: (FolderInfo) -> String
    private let rememberArea: (AreaFilter) -> Void
    /// Zählt jede Wahl von Ordner, Filter und Sortierung: Eine Antwort auf eine frühere gilt nicht mehr.
    private var listenstand = 0
    /// Welche Seite gerade geholt wird. Mit Marke: Liest ein Abgleich die Liste
    /// neu, wird die alte Seite verworfen, und die neue darf nicht auf sie warten.
    private var unterwegs: Seitenanfrage?
    private var vorladung: Task<Void, Never>?

    private struct Seitenanfrage: Equatable {
        let stand: Int
        let marke: String
    }

    nonisolated static let seite: UInt32 = 50
    nonisolated static let vorladen: UInt32 = 25

    init(
        quelle: any KernQuelle,
        zeigen: @escaping (String, String?) -> Void = { _, _ in },
        melden: @escaping (Quittung) -> Void = { _ in },
        anzeigename: @escaping (FolderInfo) -> String = { folderDisplayName(role: $0.role, label: $0.label) },
        area: AreaFilter = .all,
        rememberArea: @escaping (AreaFilter) -> Void = { _ in }
    ) {
        self.quelle = quelle
        emptyTrash = EmptyTrash(source: quelle)
        self.zeigen = zeigen
        self.melden = melden
        self.anzeigename = anzeigename
        self.area = area
        self.rememberArea = rememberArea
    }

    /// Beim ersten Erscheinen: die Konten, das erste gewählt.
    func laden() async {
        await versuchen {
            let konten = try await quelle.kern().konten()
            self.konten = konten
            if konten.isEmpty {
                laedt = false
            } else if kontoId == nil {
                await settleArea()
            }
        }
    }

    /// Show only the accounts of this area (#12120).
    func chooseArea(_ filter: AreaFilter) async {
        guard filter != area else { return }
        area = filter
        rememberArea(filter)
        await settleArea()
    }

    /// Mail of a hidden account does not stay on the screen: the first account
    /// that is shown takes its place, or an empty list.
    private func settleArea() async {
        let shown = shownAccounts
        if shown.contains(where: { $0.id == kontoId }) { return }
        if let first = shown.first {
            await kontoWaehlen(first.id)
        } else if !konten.isEmpty {
            kontoId = nil
            ordner = []
            ordnerId = nil
            listeLeeren()
            laedt = false
        }
    }

    func kontoWaehlen(_ kontoId: String) async {
        self.kontoId = kontoId
        ordner = []
        ordnerId = nil
        listeLeeren()
        await versuchen {
            let ordner = try await benannteOrdner(kontoId)
            guard self.kontoId == kontoId else { return }
            self.ordner = ordner
            if let ziel = ordner.first(where: { $0.role == .inbox }) ?? ordner.first {
                await ordnerWaehlen(ziel.id)
            } else {
                laedt = false
            }
        }
    }

    func ordnerWaehlen(_ ordnerId: String) async {
        guard let kontoId else { return }
        self.ordnerId = ordnerId
        listeLeeren()
        zeigen(kontoId, ordnerId)
        await versuchen { try await lokalLesen() }
        await abgleichen()
    }

    /// Herunterziehen: jetzt beim Server nachsehen.
    func aktualisieren() async {
        await abgleichen()
    }

    /// "Jetzt abgleichen" at an account in the folder sheet (#11907).
    func syncAccount(_ kontoId: String) async {
        // Already running: a second press changes nothing.
        guard syncingAccounts.insert(kontoId).inserted else { return }
        syncFailures[kontoId] = nil
        defer { syncingAccounts.remove(kontoId) }
        do {
            try await quelle.kern().syncAccount(kontoId: kontoId)
            guard self.kontoId == kontoId else { return }
            if ordner.isEmpty {
                // Its folder list never came (server away at startup): now it
                // opens as if just chosen.
                await kontoWaehlen(kontoId)
                return
            }
            let neu = try await benannteOrdner(kontoId)
            guard self.kontoId == kontoId else { return }
            ordner = neu
            try await lokalLesen()
            try await zaehlen()
        } catch {
            syncFailures[kontoId] = errorText(error)
        }
    }

    /// Zurück aus einem Gespräch, der Schreibmaske oder den Einstellungen:
    /// Gelesenes, Gesendetes und geänderte Konten nachziehen.
    func neuLesen() async {
        await versuchen {
            let konten = try await quelle.kern().konten()
            self.konten = konten
            let before = kontoId
            await settleArea()
            // Another account opened by itself, and without one there is nothing to read.
            if kontoId == before, konten.contains(where: { $0.id == before }) {
                try await lokalLesen()
                try await zaehlen()
            }
        }
    }

    // MARK: Blättern

    /// Das Ende der Liste ist in Sicht: die nächste Seite aus dem eigenen
    /// Bestand, und wenn der zu Ende ist, die nächsten älteren vom Server.
    func mehr() async {
        if let marke = weitereMarke {
            await naechsteSeite(ab: marke)
        } else if nachschub == .bereit, listenende == .laedt {
            await aeltereHolen()
        }
    }

    /// Entwürfe kommen auf einmal; eine laufende Seite wird nicht doppelt geholt.
    private func naechsteSeite(ab marke: String) async {
        let stand = listenstand
        let diese = Seitenanfrage(stand: stand, marke: marke)
        guard unterwegs != diese, !istEntwuerfe, let ordnerId else { return }
        unterwegs = diese
        defer { if unterwegs == diese { unterwegs = nil } }
        await versuchen {
            let seite = try await quelle.kern().gespraechsliste(
                ordnerId: ordnerId, filter: filter, marke: marke, anzahl: Self.seite, behalten: nil
            )
            // Inzwischen neu gelesen, und sie endet woanders: Angehängt fehlten dazwischen Zeilen.
            guard listenstand == stand, weitereMarke == marke else { return }
            let schon = Set(zeilen.map(\.threadId))
            zeilen += staying(seite.rows).filter { !schon.contains($0.threadId) }
            weitereMarke = seite.nextCursor
            geblaettert = true
        }
    }

    /// Die nächsten älteren Mails vom Server: von allein am Listenende oder auf Knopfdruck.
    func aeltereHolen() async {
        guard let ordnerId, !istEntwuerfe, nachschub != .laeuft else { return }
        let stand = listenstand
        nachschub = .laeuft
        let danach: Nachschub
        do {
            _ = try await quelle.kern().aeltereNachholen(ordnerId: ordnerId)
            let vorher = zeilen.count
            // Ganz neu: Eine alte Mail kann auch in ein Gespräch fallen, das schon dasteht.
            if listenstand == stand {
                try await lokalLesen(dazu: Self.seite)
                try await zaehlen()
            } else if self.ordnerId == ordnerId {
                // Inzwischen anders gefiltert oder sortiert: Geholt ist trotzdem mehr.
                try await lokalLesen()
            }
            danach = zeilen.count > vorher ? .bereit : .aufKnopfdruck
        } catch CoreError.Unreachable {
            danach = .offline
        } catch {
            danach = .gescheitert(errorText(error))
        }
        guard listenstand == stand else { return }
        nachschub = danach
        geblaettert = true
    }

    /// Liest die Ereignisse des Kerns, bis der Bildschirm geht.
    func hoeren(_ strom: AsyncStream<Event>) async {
        for await ereignis in strom {
            await verarbeiten(ereignis)
        }
    }

    func verarbeiten(_ ereignis: Event) async {
        switch ereignis {
        case let .syncFinished(kontoId, ordnerId, _, geaendert):
            // Gelungen, der Server ist also wieder da.
            syncFailures[kontoId] = nil
            if ordnerId == self.ordnerId, nachschub == .offline { nachschub = .bereit }
            guard geaendert, kontoId == self.kontoId else { return }
            await versuchen {
                if ordnerId == self.ordnerId { try await lokalLesen() }
                try await zaehlen()
            }
        case let .rowsChanged(ordnerId, neue):
            guard ordnerId == self.ordnerId else { return }
            guard listeInVorgabe else {
                // Ob und wo eine Zeile hingehört, weiss dann nur der Kern.
                await versuchen { try await lokalLesen() }
                return
            }
            let nachKennung = Dictionary(neue.map { ($0.threadId, $0) }, uniquingKeysWith: { _, letzte in letzte })
            let alt = zeilen.map { nachKennung[$0.threadId] ?? $0 }
            let bekannt = Set(alt.map(\.threadId))
            zeilen = (alt + staying(neue).filter { !bekannt.contains($0.threadId) })
                .sorted { $0.lastMessageAt > $1.lastMessageAt }
        case let .rowsGone(ordnerId, threadIds):
            guard ordnerId == self.ordnerId else { return }
            let weg = Set(threadIds)
            zeilen.removeAll { weg.contains($0.threadId) }
        case let .accountHealth(kontoId, gesundheit):
            konten = konten.map { konto in
                guard konto.id == kontoId else { return konto }
                var neu = konto
                neu.health = gesundheit
                return neu
            }
        case let .failure(text):
            meldung = text
        case let .foldersChanged(kontoId):
            guard kontoId == self.kontoId else { return }
            await versuchen {
                let neu = try await benannteOrdner(kontoId)
                if self.kontoId == kontoId { ordner = neu }
            }
        case let .moveRefused(text, refused):
            refusal = Refusal(text: text, refused: refused)
        case let .trashProgress(folderId, done, total):
            emptyTrash.progress(folderId, done, total)
        case .syncRunning, .newMail:
            // Zu sehen ist erst das Ergebnis: AbgleichFertig liest neu.
            break
        }
    }

    // MARK: Filter und Sortierung

    // Gerechnet und gemerkt wird im Kern (#11664); hier wird nur neu gelesen.

    func filtern(_ filter: ListFilter) async {
        guard filter != self.filter else { return }
        self.filter = filter
        neueWahl()
        await versuchen { try await lokalLesen(vonVorn: true) }
    }

    func sortieren(_ sortierung: RustyMailKern.SortOrder) async {
        guard sortierung != self.sortierung, let ordnerId else { return }
        self.sortierung = sortierung
        neueWahl()
        await versuchen { try await quelle.kern().sortierungSetzen(ordnerId: ordnerId, sortierung: sortierung) }
        guard self.ordnerId == ordnerId else { return }
        // Was vor dem Merken zu lesen begann, kennt noch die alte Folge.
        neueWahl()
        // Auch wenn das Merken scheiterte: Dann zeigt sie wieder, was gilt.
        await versuchen { try await lokalLesen(vonVorn: true) }
    }

    /// Die alte Marke gehört zur alten Liste; bis die neue da ist, wird nicht geblättert.
    private func neueWahl() {
        listenstand += 1
        weitereMarke = nil
        nachschub = .wartet
    }

    /// Ein anderer Ordner beginnt ungefiltert; seine Sortierung kommt mit den Zeilen.
    private func listeLeeren() {
        neueWahl()
        emptyTrash.dismiss()
        zeilen = []
        filter = .all
        sortierung = .newestFirst
        aeltereBeimServer = false
        geblaettert = false
        laedt = true
    }

    // MARK: Umzüge

    /// Ins Archiv oder in den Papierkorb — mit Rückgängig, wo das Konto die Ordner hat.
    func wegraeumen(_ threadIds: [String], nach ziel: Ziel) async {
        await umziehen(threadIds) { kern, ordnerId in
            try await kern.umziehen(ordnerId: ordnerId, threadIds: threadIds, ziel: ziel)
        }
    }

    /// The account's spam folder, which the core finds by role or name
    /// (`folder_for_role`); `nil` there and when the list already shows it.
    var spamFolder: FolderInfo? {
        guard let spam = folderForRole(folders: ordner, role: .spam), spam.id != ordnerId else { return nil }
        return spam
    }

    func verschieben(_ threadIds: [String], nachOrdnerId: String) async {
        let name = ordner.first { $0.id == nachOrdnerId }?.label ?? T.somewhereElse
        await umziehen(threadIds) { kern, ordnerId in
            quittung(
                try await kern.gespraecheVerschieben(ordnerId: ordnerId, threadIds: threadIds, nachOrdnerId: nachOrdnerId),
                { T.threadsMovedTo($0, name) }
            )
        }
    }

    func schlummern(_ threadIds: [String], bis: Int64) async {
        let wann = wannLesbar(bis: Date(millisekunden: bis), jetzt: .now)
        await umziehen(threadIds) { kern, ordnerId in
            quittung(try await kern.schlummern(ordnerId: ordnerId, threadIds: threadIds, bis: bis)) { T.threadsSnoozedUntil($0, wann) }
        }
    }

    // MARK: Flags and replies from the list (#11776)

    /// Read or unread, for one conversation or a selection. The rows change
    /// at once; the core and the server follow.
    func markRead(_ threadIds: [String], read: Bool) async {
        guard let ordnerId, !threadIds.isEmpty else { return }
        change(threadIds) { $0.unread = !read }
        await versuchen {
            let kern = try await quelle.kern()
            for threadId in threadIds {
                try await kern.gelesenSetzen(ordnerId: ordnerId, threadId: threadId, gelesen: read)
            }
            try await zaehlen()
        }
    }

    func flag(_ threadIds: [String], flagged: Bool) async {
        guard let ordnerId, !threadIds.isEmpty else { return }
        change(threadIds) { $0.flagged = flagged }
        await versuchen {
            let kern = try await quelle.kern()
            for threadId in threadIds {
                try await kern.markieren(ordnerId: ordnerId, threadId: threadId, markiert: flagged)
            }
        }
    }

    /// What a reply from the list refers to: the newest message of the
    /// conversation, as on the desktop. `nil` if it cannot be read.
    func replyTarget(_ threadId: String) async -> String? {
        guard let ordnerId else { return nil }
        do {
            return try await quelle.kern().gespraech(ordnerId: ordnerId, threadId: threadId).last?.id
        } catch {
            meldung = errorText(error)
            return nil
        }
    }

    private func change(_ threadIds: [String], _ edit: (inout ThreadSummary) -> Void) {
        let chosen = Set(threadIds)
        for position in zeilen.indices where chosen.contains(zeilen[position].threadId) {
            edit(&zeilen[position])
        }
    }

    /// Entwürfe aus der Liste verwerfen. Der Schlüssel der Zeile öffnet erst den Entwurf.
    func entwuerfeVerwerfen(_ schluessel: [String]) async {
        guard let ordnerId, !schluessel.isEmpty else { return }
        entfernen(schluessel, from: ordnerId)
        await versuchen {
            let kern = try await quelle.kern()
            for eintrag in schluessel {
                try await kern.entwurfVerwerfen(entwurfId: kern.entwurfOeffnen(ordnerId: ordnerId, schluessel: eintrag).id)
            }
            melden(Quittung(
                text: schluessel.count == 1 ? T.draftDiscarded : T.draftsDiscarded(schluessel.count),
                verschiebung: nil
            ))
            if let kontoId { try? await kern.entwuerfeAbgleichen(kontoId: kontoId) }
        }
        left(schluessel, from: ordnerId)
        await versuchen { try await lokalLesen() }
    }

    /// Die Zeilen gehen sofort, der Kern erledigt den Rest; danach wird neu gelesen.
    private func umziehen(
        _ threadIds: [String],
        _ umzug: (any KernDienst, String) async throws -> Quittung
    ) async {
        guard let ordnerId, !threadIds.isEmpty else { return }
        entfernen(threadIds, from: ordnerId)
        await versuchen {
            melden(try await umzug(quelle.kern(), ordnerId))
        }
        left(threadIds, from: ordnerId)
        await versuchen {
            try await lokalLesen()
            try await zaehlen()
        }
    }

    private func entfernen(_ threadIds: [String], from folderId: String) {
        let weg = Set(threadIds)
        leaving[folderId, default: []].formUnion(weg)
        zeilen.removeAll { weg.contains($0.threadId) }
    }

    /// The core has answered: From here on the store says what is in the
    /// folder, also what had to stay.
    private func left(_ threadIds: [String], from folderId: String) {
        leaving[folderId]?.subtract(threadIds)
    }

    /// Without the rows of this folder that are on their way out.
    private func staying(_ rows: [ThreadSummary]) -> [ThreadSummary] {
        guard let ordnerId, let gone = leaving[ordnerId], !gone.isEmpty else { return rows }
        return rows.filter { !gone.contains($0.threadId) }
    }

    // MARK: Lesen

    private func abgleichen() async {
        guard let ordnerId else { return }
        let entwuerfe = istEntwuerfe
        let kontoId = kontoId
        gleichtAb = true
        defer { gleichtAb = false }
        await versuchen {
            let kern = try await quelle.kern()
            // Erst die eigenen Entwürfe hin, dann die von anderen Geräten her.
            if entwuerfe, let kontoId { try await kern.entwuerfeAbgleichen(kontoId: kontoId) }
            try await kern.abgleichen(ordnerId: ordnerId)
            try await lokalLesen()
            // Die Ordner neu, nicht nur ihre Zahlen: „Schlummern“ entsteht beim
            // ersten Schlummern, andere legt ein anderes Gerät an.
            if let kontoId {
                let neu = try await benannteOrdner(kontoId)
                if self.kontoId == kontoId { ordner = neu }
            }
            try await zaehlen()
            vorladen(ordnerId, kern)
        }
    }

    /// Die Körper der neuesten vorladen, damit das Öffnen nicht auf den Server
    /// wartet. Kam etwas, liest die Liste einmal still neu: Aus den Mails
    /// stammen Namen und Kreise. Ein Fehler hier ist keiner fürs Lesen.
    private func vorladen(_ ordnerId: String, _ kern: any KernDienst) {
        vorladung = Task(priority: .utility) {
            guard let geholt = try? await kern.vorladen(ordnerId: ordnerId, anzahl: Self.vorladen), geholt > 0,
                  self.ordnerId == ordnerId
            else { return }
            try? await lokalLesen()
        }
    }

    /// Wartet auf das Vorladen — für Tests.
    func vorladenAbwarten() async {
        await vorladung?.value
    }

    /// `vonVorn`: nur die erste Seite — nach einer anderen Wahl ist die Länge der alten Liste egal.
    /// `dazu`: um so viele Zeilen länger als gezeigt.
    private func lokalLesen(vonVorn: Bool = false, dazu: UInt32 = 0) async throws {
        guard let ordnerId else { return }
        let stand = listenstand
        let filter = filter
        let entwuerfe = istEntwuerfe
        let kern = try await quelle.kern()
        if entwuerfe {
            let zeilen = try await kern.entwuerfe(ordnerId: ordnerId)
            uebernehmen(stand, ThreadPage(rows: zeilen, nextCursor: nil), .newestFirst)
            return
        }
        while listenstand == stand {
            // So viele wie schon gezeigt, damit ein Neulesen nicht zurückblättert.
            let gezeigt = zeilen.count
            // Those on their way out take up places in the store's answer that nobody sees.
            let belegt = UInt32(gezeigt + (leaving[ordnerId]?.count ?? 0))
            let anzahl = vonVorn ? Self.seite : max(Self.seite, belegt) + dazu
            let sortierung = try await kern.sortierung(ordnerId: ordnerId)
            let seite = try await kern.gespraechsliste(
                ordnerId: ordnerId, filter: filter, marke: nil, anzahl: anzahl, behalten: nil
            )
            // Inzwischen weitergeblättert: Diese Antwort nähme die neuen Zeilen wieder weg.
            if listenstand == stand, zeilen.count > gezeigt { continue }
            uebernehmen(stand, seite, sortierung)
            return
        }
    }

    /// Zeigt `seite` — wenn seit der Frage weder Ordner noch Filter noch Sortierung gewechselt wurden.
    private func uebernehmen(_ stand: Int, _ seite: ThreadPage, _ sortierung: RustyMailKern.SortOrder) {
        guard listenstand == stand else { return }
        zeilen = staying(seite.rows)
        weitereMarke = seite.nextCursor
        self.sortierung = sortierung
        aeltereBeimServer = seite.olderAtServer
        if nachschub == .wartet { nachschub = .bereit }
        gezeigterStand = stand
        laedt = false
    }

    /// Die Zahlen an den Ordnern, aus dem eigenen Bestand.
    private func zaehlen() async throws {
        guard let kontoId else { return }
        let zahlen = try await quelle.kern().ungelesenZaehlen(kontoId: kontoId)
        guard self.kontoId == kontoId else { return }
        ordner = ordner.map { eintrag in
            var neu = eintrag
            neu.unread = zahlen[eintrag.id] ?? eintrag.unread
            return neu
        }
    }

    private func benannteOrdner(_ kontoId: String) async throws -> [FolderInfo] {
        try await sortiert(quelle.kern().ordner(kontoId: kontoId)).map { eintrag in
            var neu = eintrag
            neu.label = anzeigename(eintrag)
            return neu
        }
    }

    private func versuchen(_ arbeit: () async throws -> Void) async {
        do {
            try await arbeit()
        } catch {
            meldung = errorText(error)
            laedt = false
        }
    }
}

/// Erst die Systemordner in fester Folge, dann die eigenen nach Namen.
func sortiert(_ ordner: [FolderInfo]) -> [FolderInfo] {
    let folge: [FolderRole] = [.inbox, .snoozed, .drafts, .sent, .archive, .spam, .trash, .other]
    return ordner.sorted { links, rechts in
        let a = folge.firstIndex(of: links.role) ?? folge.count
        let b = folge.firstIndex(of: rechts.role) ?? folge.count
        if a != b { return a < b }
        return links.label.lowercased() < rechts.label.lowercased()
    }
}

/// The folders as a tree (#11775), as the desktop draws them: a subfolder
/// directly below its parent, one level further in. The parent comes from the
/// core (`parent_id`); nothing is guessed from names. `sorted` gives the order
/// among siblings. A folder whose parent is not listed stays on level 0, and
/// folders in a cycle (no server should send one) come last on level 0.
func folderTree(_ sorted: [FolderInfo]) -> [(folder: FolderInfo, level: Int)] {
    let position = Dictionary(sorted.enumerated().map { ($0.element.id, $0.offset) }, uniquingKeysWith: { first, _ in first })
    var children = Array(repeating: [Int](), count: sorted.count)
    var roots: [Int] = []
    for (index, folder) in sorted.enumerated() {
        if let parent = folder.parentId.flatMap({ position[$0] }), parent != index {
            children[parent].append(index)
        } else {
            roots.append(index)
        }
    }
    var shown: [(folder: FolderInfo, level: Int)] = []
    var seen = Array(repeating: false, count: sorted.count)
    var stack = roots.reversed().map { ($0, 0) }
    while let (index, level) = stack.popLast() {
        guard !seen[index] else { continue }
        seen[index] = true
        shown.append((sorted[index], level))
        stack.append(contentsOf: children[index].reversed().map { ($0, level + 1) })
    }
    for index in sorted.indices where !seen[index] {
        shown.append((sorted[index], 0))
    }
    return shown
}

/// A folder mail can be moved to. A menu cannot indent, so `path` says what
/// it sits in: “Archiv / 2024”, as the assistant names folders.
struct FilingPlace: Identifiable {
    let folder: FolderInfo
    let path: String
    var id: String { folder.id }
}

/// Where mail from the folder `from` can be moved to, in the order of the
/// tree: every folder but `from` itself and the drafts.
func filingPlaces(_ sorted: [FolderInfo], from: String?) -> [FilingPlace] {
    var above: [String] = []
    return folderTree(sorted)
        .map { folder, level in
            above = above.prefix(level) + [folder.label]
            return FilingPlace(folder: folder, path: above.joined(separator: " / "))
        }
        .filter { $0.id != from && $0.folder.role != .drafts }
}

extension Date {
    init(millisekunden: Int64) {
        self.init(timeIntervalSince1970: TimeInterval(millisekunden) / 1000)
    }

    var millisekunden: Int64 {
        Int64((timeIntervalSince1970 * 1000).rounded())
    }
}
