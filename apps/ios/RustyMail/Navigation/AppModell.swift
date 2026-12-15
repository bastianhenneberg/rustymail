import Observation
@preconcurrency import RustyMailKern

/// Welche Bildschirme offen sind. Nach dem Ende des Prozesses beginnt es
/// wieder beim Start.
@MainActor
@Observable
final class AppModell {
    enum Wurzel: Equatable {
        /// Solange der Kern öffnet und die Konten gelesen werden.
        case start
        /// Es gibt noch kein Konto, also auch kein Zurück.
        case einrichten
        case postfach
    }

    private(set) var wurzel: Wurzel = .start
    var pfad: [Route] = []
    /// Die offene Schreibmaske, oder `nil`.
    var schreiben: Schreibauftrag?
    /// Warum der Start nicht weiterkam, oder `nil`.
    private(set) var startFehler: String?

    private let quelle: any KernQuelle

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    func starten() async {
        startFehler = nil
        do {
            let konten = try await quelle.kern().konten()
            ersetzen(konten.isEmpty ? .einrichten : .postfach)
        } catch {
            startFehler = alsMeldung(error)
        }
    }

    func oeffnen(_ route: Route) {
        pfad.append(route)
    }

    func zurueck() {
        if !pfad.isEmpty { pfad.removeLast() }
    }

    /// Ein Konto ist angelegt: zum Postfach, ohne Weg zurück in die Einrichtung.
    func eingerichtet() {
        ersetzen(.postfach)
    }

    /// Ein Konto ist entfernt: zurück, oder ohne Konto in die Einrichtung.
    func kontoEntfernt() async {
        do {
            if try await quelle.kern().konten().isEmpty {
                ersetzen(.einrichten)
            } else {
                zurueck()
            }
        } catch {
            startFehler = alsMeldung(error)
            ersetzen(.start)
        }
    }

    private func ersetzen(_ neu: Wurzel) {
        pfad = []
        schreiben = nil
        wurzel = neu
    }
}
