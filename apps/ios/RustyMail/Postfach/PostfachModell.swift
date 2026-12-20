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
    private(set) var konten: [KontoAnsicht] = []
    private(set) var kontoId: String?
    private(set) var ordner: [OrdnerAnsicht] = []
    private(set) var ordnerId: String?
    private(set) var zeilen: [ThreadZeile] = []
    /// Gibt es ältere Zeilen? Dann die Marke für die nächste Seite.
    private(set) var weitereMarke: String?
    /// Gilt, bis ein Ordner gewählt wird.
    private(set) var filter = Listenfilter.alle
    /// Merkt sich der Kern je Ordner.
    private(set) var sortierung = Sortierung.neuesteZuerst
    /// Beim Server können ältere Mails liegen, die diese Liste nicht kennt.
    private(set) var aeltereBeimServer = false
    /// Zu welcher Wahl die gezeigten Zeilen gehören: Ist es eine neue, beginnt die Liste oben.
    private(set) var gezeigterStand = 0
    /// Noch nichts zu zeigen.
    private(set) var laedt = true
    /// Ein Abgleich mit dem Server läuft; die Liste steht derweil.
    private(set) var gleichtAb = false
    /// Etwas für die Leiste, einmal.
    var meldung: String?

    var gewaehlterOrdner: OrdnerAnsicht? { ordner.first { $0.id == ordnerId } }
    var istEntwuerfe: Bool { gewaehlterOrdner?.rolle == .entwuerfe }
    var gewaehltesKonto: KontoAnsicht? { konten.first { $0.id == kontoId } }
    /// Alles, neueste zuerst: Dann gibt es über die Liste nichts zu sagen.
    var listeInVorgabe: Bool { filter == .alle && sortierung == .neuesteZuerst }
    /// Entwürfe sind eine eigene, kurze Liste ohne Filter und Sortierung.
    var listeWaehlbar: Bool { ordnerId != nil && !istEntwuerfe }

    private let quelle: any KernQuelle
    /// Sagt der Wache, welcher Ordner auf dem Schirm ist: Er wird im kurzen Takt nachgefragt.
    private let zeigen: (String, String?) -> Void
    /// Wohin eine Quittung geht — die Leiste.
    private let melden: (Quittung) -> Void
    /// Wie ein Ordner heisst — der Kern nennt Systemordner einheitlich.
    private let anzeigename: (OrdnerAnsicht) -> String
    /// Zählt jede Wahl von Ordner, Filter und Sortierung: Eine Antwort auf eine frühere gilt nicht mehr.
    private var listenstand = 0
    /// Für welchen Stand gerade eine Seite geholt wird.
    private var blaettertFuer: Int?
    private var vorladung: Task<Void, Never>?

    nonisolated static let seite: UInt32 = 50
    nonisolated static let vorladen: UInt32 = 25

    init(
        quelle: any KernQuelle,
        zeigen: @escaping (String, String?) -> Void = { _, _ in },
        melden: @escaping (Quittung) -> Void = { _ in },
        anzeigename: @escaping (OrdnerAnsicht) -> String = { ordnerAnzeigename(rolle: $0.rolle, beschriftung: $0.beschriftung) }
    ) {
        self.quelle = quelle
        self.zeigen = zeigen
        self.melden = melden
        self.anzeigename = anzeigename
    }

    /// Beim ersten Erscheinen: die Konten, das erste gewählt.
    func laden() async {
        await versuchen {
            let konten = try await quelle.kern().konten()
            self.konten = konten
            if kontoId == nil, let erstes = konten.first {
                await kontoWaehlen(erstes.id)
            } else if konten.isEmpty {
                laedt = false
            }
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
            if let ziel = ordner.first(where: { $0.rolle == .eingang }) ?? ordner.first {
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

    /// Zurück aus einem Gespräch, der Schreibmaske oder den Einstellungen:
    /// Gelesenes, Gesendetes und geänderte Konten nachziehen.
    func neuLesen() async {
        await versuchen {
            let konten = try await quelle.kern().konten()
            self.konten = konten
            if konten.contains(where: { $0.id == kontoId }) {
                try await lokalLesen()
                try await zaehlen()
            } else if let erstes = konten.first {
                await kontoWaehlen(erstes.id)
            }
        }
    }

    /// Das Ende der Liste ist in Sicht: die nächste Seite. Entwürfe kommen auf
    /// einmal; eine laufende Seite wird nicht doppelt geholt.
    func mehr() async {
        let stand = listenstand
        guard blaettertFuer != stand, !istEntwuerfe, let marke = weitereMarke, let ordnerId else { return }
        blaettertFuer = stand
        defer { if blaettertFuer == stand { blaettertFuer = nil } }
        await versuchen {
            let seite = try await quelle.kern().gespraechsliste(
                ordnerId: ordnerId, filter: filter, marke: marke, anzahl: Self.seite, behalten: nil
            )
            guard listenstand == stand else { return }
            let schon = Set(zeilen.map(\.threadId))
            zeilen += seite.zeilen.filter { !schon.contains($0.threadId) }
            weitereMarke = seite.weitereMarke
        }
    }

    /// Liest die Ereignisse des Kerns, bis der Bildschirm geht.
    func hoeren(_ strom: AsyncStream<Ereignis>) async {
        for await ereignis in strom {
            await verarbeiten(ereignis)
        }
    }

    func verarbeiten(_ ereignis: Ereignis) async {
        switch ereignis {
        case let .abgleichFertig(kontoId, ordnerId, _, geaendert):
            guard geaendert, kontoId == self.kontoId else { return }
            await versuchen {
                if ordnerId == self.ordnerId { try await lokalLesen() }
                try await zaehlen()
            }
        case let .zeilenGeaendert(ordnerId, neue):
            guard ordnerId == self.ordnerId else { return }
            guard listeInVorgabe else {
                // Ob und wo eine Zeile hingehört, weiss dann nur der Kern.
                await versuchen { try await lokalLesen() }
                return
            }
            let nachKennung = Dictionary(neue.map { ($0.threadId, $0) }, uniquingKeysWith: { _, letzte in letzte })
            let alt = zeilen.map { nachKennung[$0.threadId] ?? $0 }
            let bekannt = Set(alt.map(\.threadId))
            zeilen = (alt + neue.filter { !bekannt.contains($0.threadId) })
                .sorted { $0.letzteNachrichtAm > $1.letzteNachrichtAm }
        case let .zeilenWeg(ordnerId, threadIds):
            guard ordnerId == self.ordnerId else { return }
            let weg = Set(threadIds)
            zeilen.removeAll { weg.contains($0.threadId) }
        case let .kontoZustand(kontoId, gesundheit):
            konten = konten.map { konto in
                guard konto.id == kontoId else { return konto }
                var neu = konto
                neu.gesundheit = gesundheit
                return neu
            }
        case let .stoerung(text):
            meldung = text
        case .abgleichLaeuft, .neuePost:
            // Zu sehen ist erst das Ergebnis: AbgleichFertig liest neu.
            break
        }
    }

    // MARK: Filter und Sortierung

    // Gerechnet und gemerkt wird im Kern (#11664); hier wird nur neu gelesen.

    func filtern(_ filter: Listenfilter) async {
        guard filter != self.filter else { return }
        self.filter = filter
        neueWahl()
        await versuchen { try await lokalLesen(vonVorn: true) }
    }

    func sortieren(_ sortierung: Sortierung) async {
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
    }

    /// Ein anderer Ordner beginnt ungefiltert; seine Sortierung kommt mit den Zeilen.
    private func listeLeeren() {
        neueWahl()
        zeilen = []
        filter = .alle
        sortierung = .neuesteZuerst
        aeltereBeimServer = false
        laedt = true
    }

    // MARK: Umzüge

    /// Ins Archiv oder in den Papierkorb — mit Rückgängig, wo das Konto die Ordner hat.
    func wegraeumen(_ threadIds: [String], nach ziel: Ziel) async {
        await umziehen(threadIds) { kern, ordnerId in
            try await kern.umziehen(ordnerId: ordnerId, threadIds: threadIds, ziel: ziel)
        }
    }

    func verschieben(_ threadIds: [String], nachOrdnerId: String) async {
        let name = ordner.first { $0.id == nachOrdnerId }?.beschriftung ?? "anderswo"
        await umziehen(threadIds) { kern, ordnerId in
            quittung(
                try await kern.gespraecheVerschieben(ordnerId: ordnerId, threadIds: threadIds, nachOrdnerId: nachOrdnerId),
                "verschoben nach \(name)"
            )
        }
    }

    func schlummern(_ threadIds: [String], bis: Int64) async {
        let wann = wannLesbar(bis: Date(millisekunden: bis), jetzt: .now)
        await umziehen(threadIds) { kern, ordnerId in
            quittung(try await kern.schlummern(ordnerId: ordnerId, threadIds: threadIds, bis: bis), "schlummern bis \(wann)")
        }
    }

    /// Entwürfe aus der Liste verwerfen. Der Schlüssel der Zeile öffnet erst den Entwurf.
    func entwuerfeVerwerfen(_ schluessel: [String]) async {
        guard let ordnerId, !schluessel.isEmpty else { return }
        entfernen(schluessel)
        await versuchen {
            let kern = try await quelle.kern()
            for eintrag in schluessel {
                try await kern.entwurfVerwerfen(entwurfId: kern.entwurfOeffnen(ordnerId: ordnerId, schluessel: eintrag).id)
            }
            melden(Quittung(
                text: schluessel.count == 1 ? "Entwurf verworfen." : "\(schluessel.count) Entwürfe verworfen.",
                verschiebung: nil
            ))
            if let kontoId { try? await kern.entwuerfeAbgleichen(kontoId: kontoId) }
        }
        await versuchen { try await lokalLesen() }
    }

    /// Die Zeilen gehen sofort, der Kern erledigt den Rest; danach wird neu gelesen.
    private func umziehen(
        _ threadIds: [String],
        _ umzug: (any KernDienst, String) async throws -> Quittung
    ) async {
        guard let ordnerId, !threadIds.isEmpty else { return }
        entfernen(threadIds)
        await versuchen {
            melden(try await umzug(quelle.kern(), ordnerId))
        }
        await versuchen {
            try await lokalLesen()
            try await zaehlen()
        }
    }

    private func entfernen(_ threadIds: [String]) {
        let weg = Set(threadIds)
        zeilen.removeAll { weg.contains($0.threadId) }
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
    private func lokalLesen(vonVorn: Bool = false) async throws {
        guard let ordnerId else { return }
        let stand = listenstand
        let filter = filter
        let entwuerfe = istEntwuerfe
        // So viele wie schon gezeigt, damit ein Neulesen nicht zurückblättert.
        let anzahl = vonVorn ? Self.seite : max(Self.seite, UInt32(zeilen.count))
        let kern = try await quelle.kern()
        if entwuerfe {
            let zeilen = try await kern.entwuerfe(ordnerId: ordnerId)
            uebernehmen(stand, ThreadSeite(zeilen: zeilen, weitereMarke: nil), .neuesteZuerst)
        } else {
            let sortierung = try await kern.sortierung(ordnerId: ordnerId)
            let seite = try await kern.gespraechsliste(
                ordnerId: ordnerId, filter: filter, marke: nil, anzahl: anzahl, behalten: nil
            )
            uebernehmen(stand, seite, sortierung)
        }
    }

    /// Zeigt `seite` — wenn seit der Frage weder Ordner noch Filter noch Sortierung gewechselt wurden.
    private func uebernehmen(_ stand: Int, _ seite: ThreadSeite, _ sortierung: Sortierung) {
        guard listenstand == stand else { return }
        zeilen = seite.zeilen
        weitereMarke = seite.weitereMarke
        self.sortierung = sortierung
        aeltereBeimServer = seite.aeltereBeimServer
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
            neu.ungelesen = zahlen[eintrag.id] ?? eintrag.ungelesen
            return neu
        }
    }

    private func benannteOrdner(_ kontoId: String) async throws -> [OrdnerAnsicht] {
        try await sortiert(quelle.kern().ordner(kontoId: kontoId)).map { eintrag in
            var neu = eintrag
            neu.beschriftung = anzeigename(eintrag)
            return neu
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

/// Erst die Systemordner in fester Folge, dann die eigenen nach Namen.
func sortiert(_ ordner: [OrdnerAnsicht]) -> [OrdnerAnsicht] {
    let folge: [Ordnerrolle] = [.eingang, .schlummern, .entwuerfe, .gesendet, .archiv, .spam, .papierkorb, .sonstiger]
    return ordner.sorted { links, rechts in
        let a = folge.firstIndex(of: links.rolle) ?? folge.count
        let b = folge.firstIndex(of: rechts.rolle) ?? folge.count
        if a != b { return a < b }
        return links.beschriftung.lowercased() < rechts.beschriftung.lowercased()
    }
}

extension Date {
    init(millisekunden: Int64) {
        self.init(timeIntervalSince1970: TimeInterval(millisekunden) / 1000)
    }

    var millisekunden: Int64 {
        Int64((timeIntervalSince1970 * 1000).rounded())
    }
}
