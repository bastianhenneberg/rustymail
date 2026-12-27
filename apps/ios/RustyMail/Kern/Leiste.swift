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
        let verschiebung: MoveReceipt?
        /// The server refused it: the bar offers „Erneut versuchen“.
        var refused: RefusedMoves?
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

    func show(_ text: String, refused: RefusedMoves) {
        setzen(Eintrag(text: text, verschiebung: nil, refused: refused))
    }

    /// Moves or deletes once more what the server refused.
    func retryMove() async {
        guard let refused = eintrag?.refused else { return }
        schliessen()
        do {
            try await quelle.kern().retryMove(refused: refused)
        } catch {
            zeigen(errorText(error))
        }
        bestand += 1
    }

    /// The trash is being emptied: what was deleted into it a moment ago
    /// cannot be brought back any more.
    func forgetUndo(from trash: String) {
        if eintrag?.verschiebung?.toFolderId == trash { schliessen() }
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
            zeigen(errorText(error))
        }
    }

    private func setzen(_ neu: Eintrag) {
        ausblenden?.cancel()
        eintrag = neu
        // A refusal stays until the person has seen it: the mails are back.
        guard neu.refused == nil else { return }
        let dauer = anzeigedauer
        ausblenden = Task { [weak self] in
            try? await Task.sleep(for: dauer)
            guard !Task.isCancelled, self?.eintrag?.id == neu.id else { return }
            self?.eintrag = nil
        }
    }
}
