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
    private let tresor: any Keyring
    private let hoerer: any EventListener
    private var oeffnen: Task<HintergrundKern, any Error>?

    init(datenverzeichnis: URL, tresor: any Keyring, hoerer: any EventListener) {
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
            try HintergrundKern(Core(config: CoreConfig(dataDir: pfad), keyring: tresor, listener: hoerer))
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
