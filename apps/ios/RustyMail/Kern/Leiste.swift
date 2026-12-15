import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Die Leiste unten über allen Bildschirmen: ein Satz, und wo es geht
/// „Rückgängig". Sie überlebt den Bildschirm, der sie gefüllt hat — ein
/// Gespräch, das archiviert wird, schliesst sich, das Rückgängig bleibt.
@MainActor
@Observable
final class Leiste {
    struct Eintrag: Identifiable, Equatable {
        let id = UUID()
        let text: String
        let verschiebung: Verschiebung?
    }

    private(set) var eintrag: Eintrag?
    /// Steigt, wenn ein Rückgängig den Bestand geändert hat: Die Liste liest neu.
    private(set) var bestand = 0
    private let quelle: any KernQuelle
    private let anzeigedauer: Duration
    private var ausblenden: Task<Void, Never>?

    init(quelle: any KernQuelle, anzeigedauer: Duration = .seconds(8)) {
        self.quelle = quelle
        self.anzeigedauer = anzeigedauer
    }

    func zeigen(_ quittung: Quittung) {
        setzen(Eintrag(text: quittung.text, verschiebung: quittung.verschiebung))
    }

    func zeigen(_ text: String) {
        setzen(Eintrag(text: text, verschiebung: nil))
    }

    func schliessen() {
        ausblenden?.cancel()
        eintrag = nil
    }

    /// Der Kern schiebt zurück; ohne Netz liegt der Rückweg in seiner Warteschlange.
    func rueckgaengig() async {
        guard let verschiebung = eintrag?.verschiebung else { return }
        schliessen()
        do {
            try await quelle.kern().verschiebenRueckgaengig(verschiebung: verschiebung)
            bestand += 1
        } catch {
            zeigen(alsMeldung(error))
        }
    }

    private func setzen(_ neu: Eintrag) {
        ausblenden?.cancel()
        eintrag = neu
        let dauer = anzeigedauer
        ausblenden = Task { [weak self] in
            try? await Task.sleep(for: dauer)
            guard !Task.isCancelled, self?.eintrag?.id == neu.id else { return }
            self?.eintrag = nil
        }
    }
}
