import Foundation
@preconcurrency import RustyMailKern

/// Wo der Browser nach der Anmeldung bei Google oder Microsoft wieder ankommt:
/// ein Lauscher des Kerns auf diesem Gerät (`http://localhost:<port>`). Damit
/// reicht bei Microsoft die eine Umleitung `http://localhost` und bei Google
/// der eine Client „Desktop-App“ — wie auf dem Desktop. In den Tests eine
/// Attrappe.
protocol Lauscher: Sendable {
    func umleitung(_ anbieter: Provider) -> String
    /// Die Adresse, mit der der Browser zurückkam.
    func warten(_ anmeldung: BrowserLogin) async throws -> String
    /// Beendet ein laufendes ``warten(_:)``. UniFFI bricht einen Swift-`Task`
    /// nicht bis in den Kern ab — deshalb dieser Weg.
    func schliessen()
}

/// Die Adresse der App, auf die der Lauscher den Browser nach dem Code
/// weiterleitet: Sie beendet die `ASWebAuthenticationSession`. Den Code trägt
/// sie nicht, den hat dann schon der Lauscher. Das Schema ist die
/// Bundle-Kennung, der Testbau (`.testserver`) hat also sein eigenes.
enum Rueckkehr {
    static var schema: String {
        Bundle.main.bundleIdentifier ?? "de.rustymail.app"
    }

    static var adresse: String {
        "\(schema)://anmeldung"
    }
}

/// Der Lauscher aus dem Kern. Wie ``HintergrundKern``: nie auf dem
/// Hauptakteur — `oeffnen` bindet einen Port, `warten` treibt den Kern.
final class RustLauscher: Lauscher {
    private let rueckweg: LoopbackListener

    private init(_ rueckweg: LoopbackListener) {
        self.rueckweg = rueckweg
    }

    @concurrent static func oeffnen() async throws -> any Lauscher {
        try RustLauscher(LoopbackListener.open(back: Rueckkehr.adresse))
    }

    func umleitung(_ anbieter: Provider) -> String {
        rueckweg.redirect(provider: anbieter)
    }

    @concurrent func warten(_ anmeldung: BrowserLogin) async throws -> String {
        try await rueckweg.wait(login: anmeldung)
    }

    func schliessen() {
        rueckweg.cancel()
    }
}
