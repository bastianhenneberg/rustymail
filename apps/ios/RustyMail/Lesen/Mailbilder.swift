import Observation
@preconcurrency import RustyMailKern

/// Woher die Blätter eines Gesprächs ihre Bilder bekommen: über den Kern. Die
/// Zustimmung zu fremden Bildern gilt je Nachricht, solange das Gespräch offen ist —
/// oder für immer je Absender, wenn der Kern ihn freigegeben und der
/// Mailserver ihn bestätigt hat (`bilderstand`, #11657).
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

    /// What the core says about each message's remote images.
    private(set) var states: [String: RemoteContentState] = [:]

    func erlauben(_ nachrichtId: String) {
        erlaubt.insert(nachrichtId)
    }

    /// Whether this message may load remote images now.
    func allowed(_ messageId: String) -> Bool {
        erlaubt.contains(messageId) || states[messageId]?.permission == .allowed
    }

    /// Asks the core again, for these messages. A failure leaves the images
    /// blocked, which is the safe side.
    func refresh(_ messageIds: [String]) async {
        guard !messageIds.isEmpty,
              let fresh = try? await quelle.kern().bilderstand(nachrichtIds: messageIds)
        else { return }
        for state in fresh { states[state.localId] = state }
    }

    /// “Immer von … laden”: this sender from now on, on every account of the device.
    func approve(_ sender: String) async throws {
        try await quelle.kern().bilderfreigabeSetzen(absender: sender)
        await refresh(Array(states.keys))
    }

    /// “Nicht mehr automatisch laden”. What is open stays as it is — the
    /// images have been fetched already; the next mail asks again.
    func revoke(_ sender: String) async throws {
        try await quelle.kern().bilderfreigabeEntfernen(absender: sender)
        for state in states.values where state.sender == sender && state.permission == .allowed {
            erlaubt.insert(state.localId)
        }
        await refresh(Array(states.keys))
    }

    /// Für die WebView einer Nachricht. Ein Fehler des Kerns heisst „gibt es
    /// nicht“; fremde Bilder nur nach Zustimmung — ihr Abruf ist eine Lesebestätigung.
    func holen(_ nachrichtId: String, _ anfrage: Abschottung.Anfrage) async -> AttachmentContent? {
        switch anfrage {
        case let .inline(kennung):
            return Abschottung.nurBild(try? await quelle.kern().inlineBild(nachrichtId: nachrichtId, contentId: kennung))
        case let .fremd(adresse):
            guard allowed(nachrichtId) else { return nil }
            return Abschottung.nurBild(try? await quelle.kern().fremdesBild(adresse: adresse))
        case .abgelehnt:
            return nil
        }
    }
}
