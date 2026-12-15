import Foundation
@preconcurrency import RustyMailKern

/// Woher die Bildschirme den Kern bekommen. In den Tests eine Attrappe.
protocol KernQuelle: Sendable {
    func kern() async throws -> any KernDienst
}

/// Der eine Kern der App, beim ersten Bedarf geöffnet. `Kern.neu` öffnet die
/// Datenbank und blockiert dabei — also abseits des Hauptthreads. Alle übrigen
/// Aufrufe gehen über ``HintergrundKern``.
actor RustKern: KernQuelle {
    private let datenverzeichnis: URL
    private let tresor: any Tresor
    private let hoerer: any EreignisHoerer
    private var oeffnen: Task<HintergrundKern, any Error>?

    init(datenverzeichnis: URL, tresor: any Tresor, hoerer: any EreignisHoerer) {
        self.datenverzeichnis = datenverzeichnis
        self.tresor = tresor
        self.hoerer = hoerer
    }

    func kern() async throws -> any KernDienst {
        if let oeffnen {
            return try await oeffnen.value
        }
        let pfad = datenverzeichnis.path(percentEncoded: false)
        let tresor = tresor
        let hoerer = hoerer
        let aufgabe = Task.detached(priority: .userInitiated) {
            try HintergrundKern(Kern.neu(einrichtung: Einrichtung(datenverzeichnis: pfad), tresor: tresor, hoerer: hoerer))
        }
        oeffnen = aufgabe
        do {
            return try await aufgabe.value
        } catch {
            // Beim nächsten Versuch neu öffnen, statt den Fehler für immer zu behalten.
            oeffnen = nil
            throw error
        }
    }
}
