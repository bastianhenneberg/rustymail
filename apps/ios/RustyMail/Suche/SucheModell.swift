import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Sucht im eigenen Bestand eines Kontos, während getippt wird. Antworten
/// kommen in beliebiger Reihenfolge zurück; gezeigt wird nur die, die zur
/// Eingabe von jetzt passt. Beim Server sucht sie nur auf ausdrücklichen
/// Wunsch — bei IMAP ist das ein Befehl je Ordner.
@MainActor
@Observable
final class SucheModell {
    private(set) var abfrage = ""
    private(set) var treffer: [Suchtreffer] = []
    private(set) var sucht = false
    var meldung: String?
    /// Nur auf diesem Gerät gesucht — dann steht der Knopf für den Server da.
    private(set) var nurLokal = true
    private(set) var suchtAufDemServer = false
    /// Ordner (Kennungen), in denen der Server nicht suchen konnte.
    private(set) var nichtDurchsucht: [String] = []

    /// Gesucht, ohne Fehler, und nichts da — nicht: noch nichts eingegeben.
    var nichtsGefunden: Bool {
        !sucht && meldung == nil && !abfrage.trimmingCharacters(in: .whitespaces).isEmpty && treffer.isEmpty
    }

    let kontoId: String
    private let quelle: any KernQuelle
    private let tipppause: Duration
    private var laufend: Task<Void, Never>?
    private var beimServer: Task<Void, Never>?

    nonisolated static let hoechstens: UInt32 = 100

    init(quelle: any KernQuelle, kontoId: String, tipppause: Duration = .milliseconds(150)) {
        self.quelle = quelle
        self.kontoId = kontoId
        self.tipppause = tipppause
    }

    func eingeben(_ neu: String) {
        guard neu != abfrage else { return }
        beimServer?.cancel()
        laufend?.cancel()
        abfrage = neu
        nurLokal = true
        suchtAufDemServer = false
        nichtDurchsucht = []
        if neu.trimmingCharacters(in: .whitespaces).isEmpty {
            treffer = []
            sucht = false
            return
        }
        let pause = tipppause
        laufend = Task {
            try? await Task.sleep(for: pause)
            guard !Task.isCancelled else { return }
            await self.lokal(neu)
        }
    }

    /// Wartet, bis die laufende Suche fertig ist — für Tests.
    func abwarten() async {
        await laufend?.value
        await beimServer?.value
    }

    func aufDemServerSuchen() {
        let abfrage = abfrage
        guard !abfrage.trimmingCharacters(in: .whitespaces).isEmpty, !suchtAufDemServer else { return }
        suchtAufDemServer = true
        meldung = nil
        beimServer = Task {
            do {
                let ergebnis = try await self.quelle.kern().suchenAufServer(
                    kontoId: self.kontoId, abfrage: abfrage, anzahl: Self.hoechstens
                )
                guard self.abfrage == ergebnis.abfrage else { return }
                self.treffer = ergebnis.treffer
                self.sucht = false
                self.nurLokal = ergebnis.nurLokal
                self.nichtDurchsucht = ergebnis.nichtDurchsucht
            } catch {
                self.meldung = alsMeldung(error)
            }
            self.suchtAufDemServer = false
        }
    }

    private func lokal(_ abfrage: String) async {
        sucht = true
        do {
            let ergebnis = try await quelle.kern().suchen(kontoId: kontoId, abfrage: abfrage, anzahl: Self.hoechstens)
            // Inzwischen weitergetippt, oder der Server hat schon geantwortet:
            // Diese Antwort ist veraltet.
            guard self.abfrage == ergebnis.abfrage, nurLokal else { return }
            treffer = ergebnis.treffer
            sucht = false
            meldung = nil
        } catch {
            sucht = false
            meldung = alsMeldung(error)
        }
    }
}
