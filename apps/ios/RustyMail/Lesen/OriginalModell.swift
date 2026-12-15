import Observation
@preconcurrency import RustyMailKern

/// Eine HTML-Mail im Original. Die WebView fragt jedes Bild über ein eigenes
/// Schema an ([holen]); geholt wird über den Kern.
@MainActor
@Observable
final class OriginalModell {
    /// Das bereinigte HTML des Kerns, `nil` solange es kommt.
    private(set) var html: String?
    /// Lädt die Mail Bilder von fremden Servern? Dann fragt die Ansicht.
    private(set) var hatFremdes = false
    /// Die Person hat zugestimmt — nur für diese Ansicht.
    private(set) var fremdeErlaubt = false
    var meldung: String?

    private let quelle: any KernQuelle
    private let ordnerId: String
    private let threadId: String
    private let nachrichtId: String

    init(quelle: any KernQuelle, ordnerId: String, threadId: String, nachrichtId: String) {
        self.quelle = quelle
        self.ordnerId = ordnerId
        self.threadId = threadId
        self.nachrichtId = nachrichtId
    }

    func laden() async {
        do {
            let nachricht = try await quelle.kern().gespraech(ordnerId: ordnerId, threadId: threadId)
                .first { $0.id == nachrichtId }
            if case let .html(_, _, html) = nachricht?.koerper {
                self.html = html
                hatFremdes = Abschottung.hatFremdes(html)
            } else {
                meldung = "Diese Nachricht hat kein HTML."
            }
        } catch {
            meldung = alsMeldung(error)
        }
    }

    func fremdeLaden() {
        fremdeErlaubt = true
    }

    /// Für die WebView. Ein Fehler des Kerns heisst „gibt es nicht“; fremde
    /// Bilder nur nach Zustimmung — ihr Abruf ist eine Lesebestätigung.
    func holen(_ anfrage: Abschottung.Anfrage) async -> Anhanginhalt? {
        switch anfrage {
        case let .inline(kennung):
            return Abschottung.nurBild(try? await quelle.kern().inlineBild(nachrichtId: nachrichtId, contentId: kennung))
        case let .fremd(adresse):
            guard fremdeErlaubt else { return nil }
            return Abschottung.nurBild(try? await quelle.kern().fremdesBild(adresse: adresse))
        case .abgelehnt:
            return nil
        }
    }
}
