@preconcurrency import RustyMailKern

/// Der Kern, aber nie auf dem Hauptthread.
///
/// UniFFI treibt die Zukunft eines `async`-Aufrufs auf dem Ausführer, der sie
/// abwartet. Ruft ein Bildschirm (auf dem Hauptakteur) den Kern direkt, liefe
/// alles, was der Kern zwischen zwei Wartepunkten tut, womöglich dort —
/// SQLite, das Zerlegen einer Mail, der Zertifikatsprüfer. Android hat genau
/// daran gelitten (#1858). `@concurrent` legt jeden Aufruf ausdrücklich auf den
/// allgemeinen Ausführer, unabhängig davon, wie der Rufer isoliert ist.
///
/// Bewusst ausgeschrieben statt erzeugt: Eine neue Kernfunktion baut erst,
/// wenn sie hier steht.
final class HintergrundKern: KernDienst {
    private let kern: Core

    init(_ kern: Core) {
        self.kern = kern
    }

    @concurrent func konten() async throws -> [AccountInfo] {
        try await kern.accounts()
    }

    @concurrent func kontoAnlegen(entwurf: NewAccount) async throws -> String {
        try await kern.createAccount(draft: entwurf)
    }

    @concurrent func kontoBearbeiten(kontoId: String, aenderung: AccountChange) async throws {
        try await kern.editAccount(accountId: kontoId, change: aenderung)
    }

    @concurrent func kontoEinstellungen(kontoId: String) async throws -> AccountSettings {
        try await kern.accountSettings(accountId: kontoId)
    }

    @concurrent func kontoEntfernen(kontoId: String) async throws {
        try await kern.removeAccount(accountId: kontoId)
    }

    @concurrent func entwurfPruefen(entwurf: NewAccount, kontoId: String?) async throws -> Health {
        try await kern.checkDraft(draft: entwurf, accountId: kontoId)
    }

    @concurrent func signaturSetzen(kontoId: String, signatur: String?) async throws {
        try await kern.setSignature(accountId: kontoId, signature: signatur)
    }

    @concurrent func signatur(kontoId: String) async throws -> Signature {
        try await kern.signature(accountId: kontoId)
    }

    @concurrent func htmlSignaturSetzen(kontoId: String, html: String) async throws -> Signature {
        try await kern.setHtmlSignature(accountId: kontoId, html: html)
    }

    @concurrent func signaturDokumentSetzen(kontoId: String, dokument: ComposeDocument, bilder: [ComposeImage]) async throws -> Signature {
        try await kern.setSignatureDocument(accountId: kontoId, document: dokument, images: bilder)
    }

    @concurrent func signaturBilderUebernehmen(kontoId: String) async throws -> Signature {
        try await kern.adoptSignatureImages(accountId: kontoId)
    }

    @concurrent func schreibweise(kontoId: String) async throws -> Bool {
        try await kern.composeFormat(accountId: kontoId)
    }

    @concurrent func schreibweiseSetzen(kontoId: String, formatiert: Bool) async throws {
        try await kern.setComposeFormat(accountId: kontoId, formatted: formatiert)
    }

    @concurrent func setAccountArea(accountId: String, area: AccountArea) async throws {
        try await kern.setAccountArea(accountId: accountId, area: area)
    }

    @concurrent func entwurfBilderAblegen(entwurfId: String, bilder: [ComposeImage]) async throws {
        try await kern.saveDraftImages(draftId: entwurfId, images: bilder)
    }

    @concurrent func anmeldungBeginnen(anbieter: Provider, umleitung: String, kontoId: String?) async throws -> BrowserLogin {
        try await kern.beginLogin(provider: anbieter, redirect: umleitung, accountId: kontoId)
    }

    @concurrent func anmeldungAbschliessen(rueckkehr: String) async throws -> LoginResult {
        try await kern.finishLogin(callback: rueckkehr)
    }

    @concurrent func ordner(kontoId: String) async throws -> [FolderInfo] {
        try await kern.folders(accountId: kontoId)
    }

    @concurrent func ungelesenZaehlen(kontoId: String) async throws -> [String: UInt32] {
        try await kern.countUnread(accountId: kontoId)
    }

    @concurrent func abgleichen(ordnerId: String) async throws {
        try await kern.sync(folderId: ordnerId)
    }

    @concurrent func syncAccount(kontoId: String) async throws {
        try await kern.syncAccount(accountId: kontoId)
    }

    @concurrent func aeltereNachholen(ordnerId: String) async throws -> BackfillResult {
        try await kern.backfillOlder(folderId: ordnerId)
    }

    @concurrent func gesendetAbgleichen(kontoId: String) async throws -> Bool {
        try await kern.syncSent(accountId: kontoId)
    }

    @concurrent func vorladen(ordnerId: String, anzahl: UInt32) async throws -> UInt32 {
        try await kern.preload(folderId: ordnerId, count: anzahl)
    }

    @concurrent func gespraechsliste(ordnerId: String, filter: ListFilter, marke: String?, anzahl: UInt32, behalten: String?) async throws -> ThreadPage {
        try await kern.threadList(folderId: ordnerId, filter: filter, marker: marke, count: anzahl, keep: behalten)
    }

    @concurrent func sortierung(ordnerId: String) async throws -> RustyMailKern.SortOrder {
        try await kern.sortOrder(folderId: ordnerId)
    }

    @concurrent func sortierungSetzen(ordnerId: String, sortierung: RustyMailKern.SortOrder) async throws {
        try await kern.setSortOrder(folderId: ordnerId, sortOrder: sortierung)
    }

    @concurrent func beobachten(kontoId: String) async throws -> any WatchProtocol {
        try await kern.watch(accountId: kontoId)
    }

    @concurrent func gespraech(ordnerId: String, threadId: String) async throws -> [MessageInfo] {
        try await kern.thread(folderId: ordnerId, threadId: threadId)
    }

    @concurrent func gelesenSetzen(ordnerId: String, threadId: String, gelesen: Bool) async throws {
        try await kern.setSeen(folderId: ordnerId, threadId: threadId, read: gelesen)
    }

    @concurrent func nachrichtenGelesenSetzen(ordnerId: String, threadId: String, nachrichtIds: [String], gelesen: Bool) async throws {
        try await kern.setMessagesSeen(folderId: ordnerId, threadId: threadId, localIds: nachrichtIds, read: gelesen)
    }

    @concurrent func markieren(ordnerId: String, threadId: String, markiert: Bool) async throws {
        try await kern.setFlagged(folderId: ordnerId, threadId: threadId, flagged: markiert)
    }

    @concurrent func inlineBild(nachrichtId: String, contentId: String) async throws -> AttachmentContent {
        try await kern.inlineImage(localId: nachrichtId, contentId: contentId)
    }

    @concurrent func fremdesBild(adresse: String) async throws -> AttachmentContent {
        try await kern.remoteImage(address: adresse)
    }

    @concurrent func anhang(anhangId: String) async throws -> AttachmentContent {
        try await kern.attachment(attachmentId: anhangId)
    }

    @concurrent func bilderstand(nachrichtIds: [String]) async throws -> [RemoteContentState] {
        try await kern.remoteContentState(localIds: nachrichtIds)
    }

    @concurrent func bilderfreigabeSetzen(absender: String) async throws {
        try await kern.setRemoteContent(sender: absender)
    }

    @concurrent func bilderfreigabeEntfernen(absender: String) async throws {
        try await kern.removeRemoteContent(sender: absender)
    }

    @concurrent func bilderfreigaben() async throws -> [String] {
        try await kern.remoteContentPermissions()
    }

    @concurrent func entwurfAnhaengen(entwurfId: String, dateien: [DraftFile]) async throws -> [AttachmentInfo] {
        try await kern.attachToDraft(draftId: entwurfId, files: dateien)
    }

    @concurrent func entwurfAnhangEntfernen(entwurfId: String, anhangId: String) async throws -> [AttachmentInfo] {
        try await kern.removeDraftAttachment(draftId: entwurfId, attachmentId: anhangId)
    }

    @concurrent func signaturArtSetzen(kontoId: String, art: SignatureKind) async throws -> Signature {
        try await kern.setSignatureKind(accountId: kontoId, kind: art)
    }

    @concurrent func gespraecheWegraeumen(ordnerId: String, threadIds: [String], ziel: FolderRole) async throws -> MoveReceipt {
        try await kern.putThreadsAway(folderId: ordnerId, threadIds: threadIds, target: ziel)
    }

    @concurrent func gespraecheVerschieben(ordnerId: String, threadIds: [String], nachOrdnerId: String) async throws -> MoveReceipt {
        try await kern.moveThreads(folderId: ordnerId, threadIds: threadIds, toFolderId: nachOrdnerId)
    }

    @concurrent func schlummern(ordnerId: String, threadIds: [String], bis: Int64) async throws -> MoveReceipt {
        try await kern.snooze(folderId: ordnerId, threadIds: threadIds, until: bis)
    }

    @concurrent func verschiebenRueckgaengig(verschiebung: MoveReceipt) async throws {
        try await kern.undoMove(receipt: verschiebung)
    }

    @concurrent func retryMove(refused: RefusedMoves) async throws {
        try await kern.retryMove(refused: refused)
    }

    @concurrent func trashContents(folderId: String) async throws -> TrashContents {
        try await kern.trashContents(folderId: folderId)
    }

    @concurrent func emptyTrash(contents: TrashContents) async throws -> EmptiedTrash {
        try await kern.emptyTrash(contents: contents)
    }

    @concurrent func schreibvorlage(kontoId: String, art: ComposeKind, bezugNachrichtId: String?) async throws -> ComposeTemplate {
        try await kern.composeTemplate(accountId: kontoId, kind: art, referenceLocalId: bezugNachrichtId)
    }

    @concurrent func entwuerfe(ordnerId: String) async throws -> [ThreadSummary] {
        try await kern.drafts(folderId: ordnerId)
    }

    @concurrent func entwuerfeAbgleichen(kontoId: String) async throws {
        try await kern.syncDrafts(accountId: kontoId)
    }

    @concurrent func entwurfOeffnen(ordnerId: String, schluessel: String) async throws -> Draft {
        try await kern.openDraft(folderId: ordnerId, key: schluessel)
    }

    @concurrent func entwurfSpeichern(entwurfId: String, stand: Int64, inhalt: DraftContent) async throws -> [AttachmentInfo] {
        try await kern.saveDraft(draftId: entwurfId, state: stand, content: inhalt)
    }

    @concurrent func entwurfVerwerfen(entwurfId: String) async throws {
        try await kern.discardDraft(draftId: entwurfId)
    }

    @concurrent func entwurfSenden(entwurfId: String) async throws {
        try await kern.sendDraft(draftId: entwurfId)
    }

    @concurrent func entwurfVersandKlaeren(entwurfId: String, gesendet: Bool) async throws {
        try await kern.resolveDraftSubmission(draftId: entwurfId, sent: gesendet)
    }

    @concurrent func suchen(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> SearchResult {
        try await kern.search(accountId: kontoId, query: abfrage, count: anzahl)
    }

    @concurrent func suchenAufServer(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> SearchResult {
        try await kern.searchOnServer(accountId: kontoId, query: abfrage, count: anzahl)
    }

    @concurrent func sucheNachtragen(anzahl: UInt32) async throws -> UInt32 {
        try await kern.fillInSearch(count: anzahl)
    }

    // MARK: The assistant (#11776)

    // Most of these are synchronous in the core (SQLite, the Keychain vault):
    // `@concurrent` keeps them off the main thread all the same.

    @concurrent func assistentEinstellung() async throws -> AssistantSource {
        try kern.assistantSetting()
    }

    @concurrent func assistentEinstellen(quelle: AssistantSource) async throws -> AssistantSource {
        try kern.assistantConfigure(source: quelle)
    }

    @concurrent func assistentOllamaPruefen(adresse: String) async throws -> OllamaAddressInfo {
        try kern.assistantCheckOllama(address: adresse)
    }

    @concurrent func assistentOllamaModelle(adresse: String) async throws -> [String] {
        try await kern.assistantOllamaModels(address: adresse)
    }

    @concurrent func assistentSchluesselSetzen(schluessel: String) async throws {
        try kern.assistantSetKey(key: schluessel)
    }

    @concurrent func assistentSchluesselLoeschen() async throws {
        try kern.assistantDeleteKey()
    }

    @concurrent func assistentSchluesselVorhanden() async throws -> Bool {
        try kern.assistantHasKey()
    }

    @concurrent func assistentEinwilligung(kontoId: String) async throws -> Int64? {
        try kern.assistantConsent(accountId: kontoId)
    }

    @concurrent func assistentEinwilligen(kontoId: String, ja: Bool) async throws -> Int64? {
        try kern.assistantGrantConsent(accountId: kontoId, granted: ja)
    }

    @concurrent func assistentZusammenfassen(ordnerId: String, threadId: String) async throws -> String {
        try await kern.assistantSummarize(folderId: ordnerId, threadId: threadId)
    }

    @concurrent func assistentAntwortVorschlagen(ordnerId: String, threadId: String, nachrichtId: String) async throws -> String {
        try await kern.assistantSuggestReply(folderId: ordnerId, threadId: threadId, messageId: nachrichtId, hint: nil)
    }

    @concurrent func assistentAntwortUeberarbeiten(
        ordnerId: String, threadId: String, nachrichtId: String, entwurf: String, anweisungen: [String]
    ) async throws -> String {
        try await kern.assistantReviseReply(folderId: ordnerId, threadId: threadId, messageId: nachrichtId, draft: entwurf, instructions: anweisungen)
    }

    @concurrent func assistentOrdnerVorschlagen(ordnerId: String, threadId: String) async throws -> FolderSuggestion? {
        try await kern.assistantSuggestFolder(folderId: ordnerId, threadId: threadId)
    }

    @concurrent func assistentRechtschreibung(kontoId: String, text: String) async throws -> String {
        try await kern.assistantProofread(accountId: kontoId, text: text)
    }

    @concurrent func assistentUmformulieren(kontoId: String, text: String, ton: Tone) async throws -> String {
        try await kern.assistantRephrase(accountId: kontoId, text: text, tone: ton)
    }

    @concurrent func assistentLage(ordnerId: String, threadId: String) async throws -> AssistantState {
        try kern.assistantState(folderId: ordnerId, threadId: threadId)
    }

    @concurrent func assistentLageVergessen(ordnerId: String, threadId: String) async throws {
        try kern.assistantForgetState(folderId: ordnerId, threadId: threadId)
    }
}
