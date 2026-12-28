import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Ein Gespräch, älteste Nachricht zuerst. Beim Öffnen gilt es als gelesen —
/// erst nachdem es da ist, nicht schon beim Antippen: Scheitert das Laden,
/// bleibt es ungelesen.
///
/// Solange es offen ist, zieht es nach: Was ein Abgleich bringt, kommt
/// zugeklappt dazu, vor allem die eigenen Antworten aus „Gesendet“.
@MainActor
@Observable
final class GespraechModell {
    private(set) var nachrichten: [MessageInfo] = []
    /// Was davon offen steht.
    private(set) var stapel = Stapel()
    /// Die gekürzten Fassungen, je Nachricht.
    private(set) var fassungen: [String: Fassungen] = [:]
    private(set) var laedt = true
    private(set) var markiert: Bool
    var meldung: String?
    /// Archiviert, gelöscht, verschoben, geschlummert oder ungelesen: zurück.
    private(set) var weg = false
    /// Wohin es verschoben werden kann.
    private(set) var ordner: [FolderInfo] = []
    /// The same folders as the menu “Verschieben nach” shows them.
    private(set) var filingPlaces: [FilingPlace] = []

    let ordnerId: String
    let threadId: String
    var kontoId: String { kontoKennung(ausOrdner: ordnerId) }

    private let quelle: any KernQuelle
    /// Das Rückgängig zeigt die Leiste: Dieser Bildschirm geht nach dem Umzug zu.
    private let melden: (Quittung) -> Void
    private let anzeigename: (FolderInfo) -> String
    /// Laden und Nachziehen nacheinander: Eine ältere Antwort darf keine neuere überschreiben.
    private var reihe: Task<Void, Never>?

    init(
        quelle: any KernQuelle,
        ordnerId: String,
        threadId: String,
        markiert: Bool = false,
        melden: @escaping (Quittung) -> Void = { _ in },
        anzeigename: @escaping (FolderInfo) -> String = { folderDisplayName(role: $0.role, label: $0.label) }
    ) {
        self.quelle = quelle
        self.ordnerId = ordnerId
        self.threadId = threadId
        self.markiert = markiert
        self.melden = melden
        self.anzeigename = anzeigename
    }

    func laden() async {
        await nacheinander { modell in
            await modell.versuchen {
                let kern = try await modell.quelle.kern()
                let nachrichten = try await kern.gespraech(ordnerId: modell.ordnerId, threadId: modell.threadId)
                modell.fassungen = await RustyMail.fassungen(nachrichten)
                modell.nachrichten = nachrichten
                modell.stapel = .anfangs(nachrichten)
                modell.laedt = false
                if nachrichten.contains(where: \.unread) {
                    try await kern.gelesenSetzen(ordnerId: modell.ordnerId, threadId: modell.threadId, gelesen: true)
                    modell.gelesen(Set(nachrichten.map(\.id)))
                }
            }
        }
        await ordnerHolen()
    }

    /// Liest die Ereignisse des Kerns, bis der Bildschirm geht.
    func hoeren(_ strom: AsyncStream<Event>) async {
        var gesehen: Set<String> = []
        for await ereignis in strom {
            guard case let .syncFinished(kontoId, ordnerId, _, geaendert) = ereignis, kontoId == self.kontoId else { continue }
            // Der erste Abgleich eines Ordners zählt auch ohne Änderung: Oft
            // kennt der Kern „Gesendet“ erst dann.
            if gesehen.insert(ordnerId).inserted || geaendert { await nachziehen() }
        }
    }

    /// Still: Was dasteht, ist zu lesen, auch wenn das hier scheitert — der
    /// nächste Abgleich versucht es wieder.
    private func nachziehen() async {
        await nacheinander { modell in
            guard !modell.nachrichten.isEmpty,
                  let frisch = try? await modell.quelle.kern().gespraech(ordnerId: modell.ordnerId, threadId: modell.threadId)
            else { return }
            let nachrichten = nachgezogen(modell.nachrichten, frisch)
            modell.fassungen = await RustyMail.fassungen(nachrichten)
            modell.nachrichten = nachrichten
        }
    }

    /// Auf- und zuklappen. Eine ungelesene Nachricht, die dabei aufgeht, gilt als gelesen.
    func umklappen(_ schritt: (inout Stapel) -> Void) async {
        schritt(&stapel)
        let neue = nachrichten.filter { $0.unread && stapel.offen.contains($0.id) }.map(\.id)
        guard !neue.isEmpty else { return }
        await versuchen {
            try await quelle.kern().nachrichtenGelesenSetzen(ordnerId: ordnerId, threadId: threadId, nachrichtIds: neue, gelesen: true)
            gelesen(Set(neue))
        }
    }

    private func gelesen(_ ids: Set<String>) {
        nachrichten = nachrichten.map { nachricht in
            var neu = nachricht
            if ids.contains(nachricht.id) { neu.unread = false }
            return neu
        }
    }

    private func nacheinander(_ arbeit: @escaping @MainActor (GespraechModell) async -> Void) async {
        let vorher = reihe
        let neu = Task {
            await vorher?.value
            await arbeit(self)
        }
        reihe = neu
        // Geht der Bildschirm zu, endet auch diese Arbeit.
        await withTaskCancellationHandler {
            await neu.value
        } onCancel: {
            neu.cancel()
        }
    }

    func markieren() async {
        let neu = !markiert
        await versuchen {
            try await quelle.kern().markieren(ordnerId: ordnerId, threadId: threadId, markiert: neu)
            markiert = neu
        }
    }

    func ungelesen() async {
        await versuchen {
            try await quelle.kern().gelesenSetzen(ordnerId: ordnerId, threadId: threadId, gelesen: false)
            weg = true
        }
    }

    func archivieren() async {
        await umziehen { kern, ordnerId, threadId in
            try await kern.umziehen(ordnerId: ordnerId, threadIds: [threadId], ziel: .archiv)
        }
    }

    func loeschen() async {
        await umziehen { kern, ordnerId, threadId in
            try await kern.umziehen(ordnerId: ordnerId, threadIds: [threadId], ziel: .papierkorb)
        }
    }

    func schlummern(bis: Int64) async {
        let wann = wannLesbar(bis: Date(millisekunden: bis), jetzt: .now)
        await umziehen { kern, ordnerId, threadId in
            quittung(try await kern.schlummern(ordnerId: ordnerId, threadIds: [threadId], bis: bis)) { T.threadsSnoozedUntil($0, wann) }
        }
    }

    /// `name`: how to call the folder, if the caller knows it.
    func verschieben(nachOrdnerId: String, name bekannt: String? = nil) async {
        let name = bekannt ?? ordner.first { $0.id == nachOrdnerId }?.label ?? T.somewhereElse
        await umziehen { kern, ordnerId, threadId in
            quittung(
                try await kern.gespraecheVerschieben(ordnerId: ordnerId, threadIds: [threadId], nachOrdnerId: nachOrdnerId),
                { T.threadsMovedTo($0, name) }
            )
        }
    }

    /// Die Ordner für „Verschieben nach“, mit den Namen wie in der Ordnerwahl.
    private func ordnerHolen() async {
        guard let alle = try? await quelle.kern().ordner(kontoId: kontoId) else { return }
        let named = sortiert(alle).map { eintrag in
            var neu = eintrag
            neu.label = anzeigename(eintrag)
            return neu
        }
        filingPlaces = RustyMail.filingPlaces(named, from: ordnerId)
        ordner = filingPlaces.map(\.folder)
    }

    private func umziehen(_ umzug: (any KernDienst, String, String) async throws -> Quittung) async {
        await versuchen {
            melden(try await umzug(quelle.kern(), ordnerId, threadId))
            weg = true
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
