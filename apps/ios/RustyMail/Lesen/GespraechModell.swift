import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Ein Gespräch, älteste Nachricht zuerst. Beim Öffnen gilt es als gelesen —
/// erst nachdem es da ist, nicht schon beim Antippen: Scheitert das Laden,
/// bleibt es ungelesen.
@MainActor
@Observable
final class GespraechModell {
    private(set) var nachrichten: [NachrichtAnsicht] = []
    private(set) var laedt = true
    private(set) var markiert: Bool
    var meldung: String?
    /// Archiviert, gelöscht, verschoben, geschlummert oder ungelesen: zurück.
    private(set) var weg = false
    /// Wohin es verschoben werden kann.
    private(set) var ordner: [OrdnerAnsicht] = []

    let ordnerId: String
    let threadId: String
    var kontoId: String { kontoKennung(ausOrdner: ordnerId) }

    private let quelle: any KernQuelle
    /// Das Rückgängig zeigt die Leiste: Dieser Bildschirm geht nach dem Umzug zu.
    private let melden: (Quittung) -> Void
    private let anzeigename: (OrdnerAnsicht) -> String

    init(
        quelle: any KernQuelle,
        ordnerId: String,
        threadId: String,
        markiert: Bool = false,
        melden: @escaping (Quittung) -> Void = { _ in },
        anzeigename: @escaping (OrdnerAnsicht) -> String = { ordnerAnzeigename(rolle: $0.rolle, beschriftung: $0.beschriftung) }
    ) {
        self.quelle = quelle
        self.ordnerId = ordnerId
        self.threadId = threadId
        self.markiert = markiert
        self.melden = melden
        self.anzeigename = anzeigename
    }

    func laden() async {
        await versuchen {
            let kern = try await quelle.kern()
            let nachrichten = try await kern.gespraech(ordnerId: ordnerId, threadId: threadId)
            self.nachrichten = nachrichten
            laedt = false
            if nachrichten.contains(where: \.ungelesen) {
                try await kern.gelesenSetzen(ordnerId: ordnerId, threadId: threadId, gelesen: true)
            }
        }
        await ordnerHolen()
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
            quittung(try await kern.schlummern(ordnerId: ordnerId, threadIds: [threadId], bis: bis), "schlummert bis \(wann)")
        }
    }

    func verschieben(nachOrdnerId: String) async {
        let name = ordner.first { $0.id == nachOrdnerId }?.beschriftung ?? "anderswo"
        await umziehen { kern, ordnerId, threadId in
            quittung(
                try await kern.gespraecheVerschieben(ordnerId: ordnerId, threadIds: [threadId], nachOrdnerId: nachOrdnerId),
                "verschoben nach \(name)"
            )
        }
    }

    /// Die Ordner für „Verschieben nach“, mit den Namen wie in der Ordnerwahl.
    private func ordnerHolen() async {
        guard let alle = try? await quelle.kern().ordner(kontoId: kontoId) else { return }
        ordner = sortiert(alle.filter { $0.id != ordnerId && $0.rolle != .entwuerfe }).map { eintrag in
            var neu = eintrag
            neu.beschriftung = anzeigename(eintrag)
            return neu
        }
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
            meldung = alsMeldung(error)
            laedt = false
        }
    }
}
