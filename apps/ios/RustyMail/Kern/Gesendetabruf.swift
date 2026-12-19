@preconcurrency import RustyMailKern

/// Gleicht „Gesendet“ ab: Daraus kommen die eigenen Antworten eines
/// Gesprächs, und den Ordner öffnet kaum jemand. Einmal je Konto und Lauf der
/// App, und erst nach dem ersten Abgleich des Eingangs — beide teilen sich eine
/// Verbindung, und der Eingang soll nicht warten. Danach hält ihn der
/// Beobachter des Kerns frisch, aber erst nach Minuten.
@MainActor
final class Gesendetabruf {
    private let quelle: any KernQuelle
    private var erledigt: Set<String> = []

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    func hoeren(_ strom: AsyncStream<Ereignis>) async {
        for await ereignis in strom {
            guard case let .abgleichFertig(kontoId, _, _, _) = ereignis, !erledigt.contains(kontoId) else { continue }
            if await holen(kontoId) { erledigt.insert(kontoId) }
        }
    }

    /// Scheitert still, das kostet nur die eigenen Antworten. `false` auch,
    /// solange der Kern den Ordner noch nicht kennt: Der nächste Abgleich
    /// versucht es wieder.
    @discardableResult
    func holen(_ kontoId: String) async -> Bool {
        (try? await quelle.kern().gesendetAbgleichen(kontoId: kontoId)) ?? false
    }
}
