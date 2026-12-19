import Observation
@preconcurrency import RustyMailKern

/// Woher die Blätter eines Gesprächs ihre Bilder bekommen: über den Kern. Die
/// Zustimmung zu fremden Bildern gilt je Nachricht, solange das Gespräch offen ist.
@MainActor
@Observable
final class Mailbilder {
    /// Nachrichten, deren fremde Bilder die Person erlaubt hat.
    private(set) var erlaubt: Set<String> = []

    /// Wie hoch ein Blatt zuletzt war, je Nachricht. Aus dem Bild gerollt, baut
    /// die Liste es ab; kommt es wieder, hält die Höhe den Platz, sonst
    /// spränge das Gespräch.
    @ObservationIgnored var masse: [String: Blattmass] = [:]

    private let quelle: any KernQuelle

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    func erlauben(_ nachrichtId: String) {
        erlaubt.insert(nachrichtId)
    }

    /// Für die WebView einer Nachricht. Ein Fehler des Kerns heisst „gibt es
    /// nicht“; fremde Bilder nur nach Zustimmung — ihr Abruf ist eine Lesebestätigung.
    func holen(_ nachrichtId: String, _ anfrage: Abschottung.Anfrage) async -> Anhanginhalt? {
        switch anfrage {
        case let .inline(kennung):
            return Abschottung.nurBild(try? await quelle.kern().inlineBild(nachrichtId: nachrichtId, contentId: kennung))
        case let .fremd(adresse):
            guard erlaubt.contains(nachrichtId) else { return nil }
            return Abschottung.nurBild(try? await quelle.kern().fremdesBild(adresse: adresse))
        case .abgelehnt:
            return nil
        }
    }
}
