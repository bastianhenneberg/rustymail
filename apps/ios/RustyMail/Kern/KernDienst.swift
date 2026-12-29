@preconcurrency import RustyMailKern

/// Was die Bildschirme vom Kern brauchen. Auf dem Gerät ``HintergrundKern``,
/// in den Tests eine Attrappe ohne Rust-Bibliothek.
///
/// Bewusst eine eigene Liste statt `KernProtocol`: Eine Kernfunktion, die die
/// App benutzt, steht hier und in ``HintergrundKern`` — wer sie dort vergisst,
/// bekommt keinen Bau, statt eines Aufrufs auf dem Hauptthread.
protocol KernDienst: Sendable {
    func konten() async throws -> [AccountInfo]
    func kontoAnlegen(entwurf: NewAccount) async throws -> String
    func kontoBearbeiten(kontoId: String, aenderung: AccountChange) async throws
    func kontoEinstellungen(kontoId: String) async throws -> AccountSettings
    func kontoEntfernen(kontoId: String) async throws
    func entwurfPruefen(entwurf: NewAccount, kontoId: String?) async throws -> Health
    func signaturSetzen(kontoId: String, signatur: String?) async throws
    func signatur(kontoId: String) async throws -> Signature
    func htmlSignaturSetzen(kontoId: String, html: String) async throws -> Signature
    func signaturDokumentSetzen(kontoId: String, dokument: ComposeDocument, bilder: [ComposeImage]) async throws -> Signature
    func signaturBilderUebernehmen(kontoId: String) async throws -> Signature
    func signaturArtSetzen(kontoId: String, art: SignatureKind) async throws -> Signature
    func schreibweise(kontoId: String) async throws -> Bool
    func schreibweiseSetzen(kontoId: String, formatiert: Bool) async throws
    func setAccountArea(accountId: String, area: AccountArea) async throws
    func anmeldungBeginnen(anbieter: Provider, umleitung: String, kontoId: String?) async throws -> BrowserLogin
    func anmeldungAbschliessen(rueckkehr: String) async throws -> LoginResult

    func ordner(kontoId: String) async throws -> [FolderInfo]
    func ungelesenZaehlen(kontoId: String) async throws -> [String: UInt32]
    func abgleichen(ordnerId: String) async throws
    /// The whole account: queue first, then its folders.
    func syncAccount(kontoId: String) async throws
    func aeltereNachholen(ordnerId: String) async throws -> BackfillResult
    func gesendetAbgleichen(kontoId: String) async throws -> Bool
    func vorladen(ordnerId: String, anzahl: UInt32) async throws -> UInt32
    func gespraechsliste(ordnerId: String, filter: ListFilter, marke: String?, anzahl: UInt32, behalten: String?) async throws -> ThreadPage
    func sortierung(ordnerId: String) async throws -> RustyMailKern.SortOrder
    func sortierungSetzen(ordnerId: String, sortierung: RustyMailKern.SortOrder) async throws
    func beobachten(kontoId: String) async throws -> any WatchProtocol

    func gespraech(ordnerId: String, threadId: String) async throws -> [MessageInfo]
    func gelesenSetzen(ordnerId: String, threadId: String, gelesen: Bool) async throws
    func nachrichtenGelesenSetzen(ordnerId: String, threadId: String, nachrichtIds: [String], gelesen: Bool) async throws
    func markieren(ordnerId: String, threadId: String, markiert: Bool) async throws
    func inlineBild(nachrichtId: String, contentId: String) async throws -> AttachmentContent
    func fremdesBild(adresse: String) async throws -> AttachmentContent
    func anhang(anhangId: String) async throws -> AttachmentContent
    func bilderstand(nachrichtIds: [String]) async throws -> [RemoteContentState]
    func bilderfreigabeSetzen(absender: String) async throws
    func bilderfreigabeEntfernen(absender: String) async throws
    func bilderfreigaben() async throws -> [String]

    // The assistant (#11776): one source for every account, consent per account.
    func assistentEinstellung() async throws -> AssistantSource
    func assistentEinstellen(quelle: AssistantSource) async throws -> AssistantSource
    func assistentOllamaPruefen(adresse: String) async throws -> OllamaAddressInfo
    func assistentOllamaModelle(adresse: String) async throws -> [String]
    func assistentSchluesselSetzen(schluessel: String) async throws
    func assistentSchluesselLoeschen() async throws
    func assistentSchluesselVorhanden() async throws -> Bool
    func assistentEinwilligung(kontoId: String) async throws -> Int64?
    func assistentEinwilligen(kontoId: String, ja: Bool) async throws -> Int64?
    func assistentZusammenfassen(ordnerId: String, threadId: String) async throws -> String
    func assistentAntwortVorschlagen(ordnerId: String, threadId: String, nachrichtId: String) async throws -> String
    func assistentAntwortUeberarbeiten(ordnerId: String, threadId: String, nachrichtId: String, entwurf: String, anweisungen: [String]) async throws -> String
    /// `nil`: no folder fits.
    func assistentOrdnerVorschlagen(ordnerId: String, threadId: String) async throws -> FolderSuggestion?
    func assistentRechtschreibung(kontoId: String, text: String) async throws -> String
    func assistentUmformulieren(kontoId: String, text: String, ton: Tone) async throws -> String
    func assistentLage(ordnerId: String, threadId: String) async throws -> AssistantState
    func assistentLageVergessen(ordnerId: String, threadId: String) async throws

    func gespraecheWegraeumen(ordnerId: String, threadIds: [String], ziel: FolderRole) async throws -> MoveReceipt
    func gespraecheVerschieben(ordnerId: String, threadIds: [String], nachOrdnerId: String) async throws -> MoveReceipt
    func schlummern(ordnerId: String, threadIds: [String], bis: Int64) async throws -> MoveReceipt
    func verschiebenRueckgaengig(verschiebung: MoveReceipt) async throws
    func retryMove(refused: RefusedMoves) async throws
    func trashContents(folderId: String) async throws -> TrashContents
    func emptyTrash(contents: TrashContents) async throws -> EmptiedTrash

    func schreibvorlage(kontoId: String, art: ComposeKind, bezugNachrichtId: String?) async throws -> ComposeTemplate
    func entwuerfe(ordnerId: String) async throws -> [ThreadSummary]
    func entwuerfeAbgleichen(kontoId: String) async throws
    func entwurfOeffnen(ordnerId: String, schluessel: String) async throws -> Draft
    func entwurfSpeichern(entwurfId: String, stand: Int64, inhalt: DraftContent) async throws -> [AttachmentInfo]
    func entwurfBilderAblegen(entwurfId: String, bilder: [ComposeImage]) async throws
    func entwurfAnhaengen(entwurfId: String, dateien: [DraftFile]) async throws -> [AttachmentInfo]
    func entwurfAnhangEntfernen(entwurfId: String, anhangId: String) async throws -> [AttachmentInfo]
    func entwurfVerwerfen(entwurfId: String) async throws
    func entwurfSenden(entwurfId: String) async throws
    func entwurfVersandKlaeren(entwurfId: String, gesendet: Bool) async throws

    func suchen(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> SearchResult
    func suchenAufServer(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> SearchResult
    func sucheNachtragen(anzahl: UInt32) async throws -> UInt32
}
