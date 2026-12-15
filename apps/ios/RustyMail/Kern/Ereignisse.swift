import Synchronization
@preconcurrency import RustyMailKern

/// Was der Kern von sich aus meldet. ``hoere(ereignis:)`` läuft auf einem
/// Thread des Kerns, nie auf dem Hauptthread: Hier wird nur weitergereicht.
/// Jeder Bildschirm holt sich mit ``strom()`` seinen eigenen Strom und liest
/// ihn in seinem eigenen Takt.
final class Ereignisse: EreignisHoerer {
    private let abonnenten = Mutex<[Int: AsyncStream<Ereignis>.Continuation]>([:])
    private let naechste = Atomic<Int>(0)

    func hoere(ereignis: Ereignis) {
        for fortsetzung in abonnenten.withLock({ Array($0.values) }) {
            fortsetzung.yield(ereignis)
        }
    }

    /// Ein Abgleich vieler Ordner meldet in Schüben; verloren gehen darf
    /// höchstens das Älteste, und das ist dann ohnehin überholt.
    func strom() -> AsyncStream<Ereignis> {
        let (strom, fortsetzung) = AsyncStream.makeStream(of: Ereignis.self, bufferingPolicy: .bufferingNewest(64))
        let nummer = naechste.add(1, ordering: .relaxed).newValue
        abonnenten.withLock { $0[nummer] = fortsetzung }
        fortsetzung.onTermination = { [weak self] _ in
            self?.abonnenten.withLock { _ = $0.removeValue(forKey: nummer) }
        }
        return strom
    }
}
