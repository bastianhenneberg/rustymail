import Foundation
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Der Kern ohne Rust: was die Tests hineinlegen, kommt heraus; was die
/// Bildschirme rufen, steht in `aufrufe`. Ein Akteur, weil die Modelle ihn
/// abseits des Hauptakteurs rufen.
actor Attrappe: KernDienst {
    var kontenListe: [AccountInfo] = []
    var ordnerJeKonto: [String: [FolderInfo]] = [:]
    var zeilenJeOrdner: [String: [ThreadSummary]] = [:]
    /// Was erst `abgleichen` in den Ordner holt.
    var beimServer: [String: [ThreadSummary]] = [:]
    var weitereMarke: String?
    var folgeseite: [ThreadSummary] = []
    var aeltereBeimServer = false
    /// Blättert wie der Kern durch `zeilenJeOrdner`: Die Marke ist die Stelle, dahinter `markenart`.
    var seitenweise = false
    var markenart = "a"
    /// Was jedes `aeltereNachholen` der Reihe nach in den Ordner holt.
    var schuebe: [[ThreadSummary]] = []
    /// Hält das nächste Nachholen an, bis `weiterholen` kommt.
    var nachholenAnhalten = false
    /// Holds the next account sync until `releaseSync`.
    var syncHolds = false
    /// Holds the next move until `releaseMove`: The core asks the server for its folders first.
    var moveHolds = false
    private var heldMove: CheckedContinuation<Void, Never>?
    private var heldSync: CheckedContinuation<Void, Never>?
    private var angehaltenesNachholen: CheckedContinuation<Void, Never>?
    /// Was `sortierungSetzen` je Ordner gemerkt hat.
    var sortierungen: [String: RustyMailKern.SortOrder] = [:]
    /// Jede Frage nach der Liste, mit der Sortierung, die dabei galt.
    private(set) var gefragt: [Listenfrage] = []
    /// Hält die nächste Frage nach der Liste an, bis `weiterlesen` kommt.
    var listeAnhalten = false
    private var angehalten: CheckedContinuation<Void, Never>?
    var nachrichtenJeGespraech: [String: [MessageInfo]] = [:]
    var befund: Health = .good
    var vorlage: ComposeTemplate?
    var entwurf: Draft?
    var verschiebung = MoveReceipt(
        fromFolderId: "k/INBOX", toFolderId: "k/Archiv", threads: 1, messageIds: ["<a@b>"],
        withoutId: 0, keyword: nil, snoozed: false
    )
    var suche: @Sendable (String) -> SearchResult = { SearchResult(query: $0, hits: [], localOnly: true, notSearchedFolders: []) }
    var serversuche: @Sendable (String) -> SearchResult = { SearchResult(query: $0, hits: [], localOnly: false, notSearchedFolders: []) }
    var einstellungen: AccountSettings?
    var ungelesen: [String: UInt32] = [:]
    /// Ob der Kern den Ordner „Gesendet“ schon kennt.
    var gesendetBekannt = true
    /// Wie viele Mails `vorladen` geholt haben will.
    var vorgeladen: UInt32 = 0
    /// Methodenname → Fehler, den sie wirft.
    var fehler: [String: CoreError] = [:]
    private(set) var aufrufe: [String] = []
    private(set) var gespeichert: [(stand: Int64, inhalt: DraftContent)] = []
    private(set) var angelegt: [NewAccount] = []
    private(set) var signaturen: [String?] = []
    /// Was `signatur` liefert; ohne Angabe die Klartext-Signatur der Einstellungen.
    var signaturStand: Signature?
    var formatiertSchreiben = true
    private(set) var signaturDokumente: [(dokument: ComposeDocument, bilder: [ComposeImage])] = []
    private(set) var schreibweisen: [Bool] = []
    private(set) var areas: [(accountId: String, area: AccountArea)] = []
    /// Whether `anmeldungAbschliessen` created the account.
    var newAccount = true
    private(set) var abgelegteBilder: [[ComposeImage]] = []
    private(set) var begonnen: [(anbieter: Provider, umleitung: String)] = []
    private(set) var abgeschlossen: [String] = []

    func aendern(_ aenderung: @Sendable (isolated Attrappe) -> Void) {
        aenderung(self)
    }

    private func ruf(_ name: String) throws {
        aufrufe.append(name)
        if let fehler = fehler[name] { throw fehler }
    }

    func konten() async throws -> [AccountInfo] {
        try ruf("konten")
        return kontenListe
    }

    func kontoAnlegen(entwurf: NewAccount) async throws -> String {
        try ruf("kontoAnlegen")
        angelegt.append(entwurf)
        return "neu"
    }

    func kontoBearbeiten(kontoId: String, aenderung: AccountChange) async throws {
        try ruf("kontoBearbeiten")
    }

    func kontoEinstellungen(kontoId: String) async throws -> AccountSettings {
        try ruf("kontoEinstellungen")
        guard let einstellungen else { throw CoreError.NotFound(what: kontoId) }
        return einstellungen
    }

    func kontoEntfernen(kontoId: String) async throws {
        try ruf("kontoEntfernen")
    }

    func entwurfPruefen(entwurf: NewAccount, kontoId: String?) async throws -> Health {
        try ruf("entwurfPruefen")
        return befund
    }

    func signaturSetzen(kontoId: String, signatur: String?) async throws {
        try ruf("signaturSetzen")
        signaturen.append(signatur)
    }

    func signatur(kontoId: String) async throws -> Signature {
        try ruf("signatur")
        return signaturStand ?? Signature(
            kind: .text, text: einstellungen?.signature, html: nil, images: [], textVersion: einstellungen?.signature ?? "",
            remoteImages: 0, hints: []
        )
    }

    func htmlSignaturSetzen(kontoId: String, html: String) async throws -> Signature {
        try ruf("htmlSignaturSetzen")
        let stand = Signature(kind: .html, text: nil, html: html, images: [], textVersion: "", remoteImages: 0, hints: ["Bereinigt."])
        signaturStand = stand
        return stand
    }

    func signaturDokumentSetzen(kontoId: String, dokument: ComposeDocument, bilder: [ComposeImage]) async throws -> Signature {
        try ruf("signaturDokumentSetzen")
        signaturDokumente.append((dokument, bilder))
        return Signature(kind: .html, text: nil, html: composeDocumentToHtml(document: dokument), images: [], textVersion: "", remoteImages: 0, hints: [])
    }

    func signaturBilderUebernehmen(kontoId: String) async throws -> Signature {
        try ruf("signaturBilderUebernehmen")
        return try await signatur(kontoId: kontoId)
    }

    func schreibweise(kontoId: String) async throws -> Bool {
        try ruf("schreibweise")
        return formatiertSchreiben
    }

    func schreibweiseSetzen(kontoId: String, formatiert: Bool) async throws {
        try ruf("schreibweiseSetzen")
        schreibweisen.append(formatiert)
    }

    func setAccountArea(accountId: String, area: AccountArea) async throws {
        try ruf("setAccountArea")
        areas.append((accountId, area))
    }

    func anmeldungBeginnen(anbieter: Provider, umleitung: String, kontoId: String?) async throws -> BrowserLogin {
        try ruf("anmeldungBeginnen")
        begonnen.append((anbieter, umleitung))
        return BrowserLogin(address: "https://anbieter.example/anmelden?state=z", id: "z")
    }

    func anmeldungAbschliessen(rueckkehr: String) async throws -> LoginResult {
        try ruf("anmeldungAbschliessen")
        abgeschlossen.append(rueckkehr)
        return LoginResult(accountId: "neu", new: newAccount, health: .good)
    }

    func ordner(kontoId: String) async throws -> [FolderInfo] {
        try ruf("ordner")
        return ordnerJeKonto[kontoId] ?? []
    }

    func ungelesenZaehlen(kontoId: String) async throws -> [String: UInt32] {
        try ruf("ungelesenZaehlen")
        return ungelesen
    }

    func abgleichen(ordnerId: String) async throws {
        try ruf("abgleichen:\(ordnerId)")
        if let neue = beimServer.removeValue(forKey: ordnerId) { zeilenJeOrdner[ordnerId, default: []] += neue }
    }

    /// Brings what waits at the server into every folder of the account.
    func syncAccount(kontoId: String) async throws {
        try ruf("syncAccount:\(kontoId)")
        if syncHolds {
            syncHolds = false
            await withCheckedContinuation { heldSync = $0 }
        }
        for ordner in ordnerJeKonto[kontoId] ?? [] {
            if let neue = beimServer.removeValue(forKey: ordner.id) { zeilenJeOrdner[ordner.id, default: []] += neue }
        }
    }

    /// Whether an account sync is being held right now.
    var holdsSync: Bool { heldSync != nil }

    func releaseSync() {
        heldSync?.resume()
        heldSync = nil
    }

    /// Whether a move is being held right now.
    var holdsMove: Bool { heldMove != nil }

    func releaseMove() {
        heldMove?.resume()
        heldMove = nil
    }

    func aeltereNachholen(ordnerId: String) async throws -> BackfillResult {
        try ruf("aeltereNachholen")
        if nachholenAnhalten {
            nachholenAnhalten = false
            await withCheckedContinuation { angehaltenesNachholen = $0 }
        }
        let schub = schuebe.isEmpty ? [] : schuebe.removeFirst()
        zeilenJeOrdner[ordnerId, default: []] += schub
        return BackfillResult(newOnes: UInt32(schub.count), moreAtServer: !schuebe.isEmpty)
    }

    /// Ob ein Nachholen gerade angehalten ist.
    var haeltNachholen: Bool { angehaltenesNachholen != nil }

    func weiterholen() {
        angehaltenesNachholen?.resume()
        angehaltenesNachholen = nil
    }

    func gesendetAbgleichen(kontoId: String) async throws -> Bool {
        try ruf("gesendetAbgleichen:\(kontoId)")
        return gesendetBekannt
    }

    func vorladen(ordnerId: String, anzahl: UInt32) async throws -> UInt32 {
        try ruf("vorladen")
        return vorgeladen
    }

    func gespraechsliste(ordnerId: String, filter: ListFilter, marke: String?, anzahl: UInt32, behalten: String?) async throws -> ThreadPage {
        try ruf(marke == nil ? "gespraechsliste" : "gespraechsliste:\(marke ?? "")")
        let sortierung = sortierungen[ordnerId] ?? .newestFirst
        gefragt.append(Listenfrage(filter: filter, sortierung: sortierung, marke: marke, anzahl: anzahl))
        let seite = if seitenweise {
            ausschnitt(gefiltert(zeilenJeOrdner[ordnerId] ?? [], filter, sortierung), marke, Int(anzahl))
        } else if marke != nil {
            ThreadPage(rows: folgeseite, nextCursor: nil)
        } else {
            ThreadPage(
                rows: gefiltert(zeilenJeOrdner[ordnerId] ?? [], filter, sortierung),
                nextCursor: weitereMarke, olderAtServer: aeltereBeimServer
            )
        }
        if listeAnhalten {
            listeAnhalten = false
            await withCheckedContinuation { angehalten = $0 }
        }
        return seite
    }

    private func ausschnitt(_ zeilen: [ThreadSummary], _ marke: String?, _ anzahl: Int) -> ThreadPage {
        let ab = marke.flatMap { Int($0.dropLast()) } ?? 0
        let bis = min(zeilen.count, ab + anzahl)
        return ThreadPage(
            rows: Array(zeilen[ab..<bis]), nextCursor: bis < zeilen.count ? "\(bis)\(markenart)" : nil,
            olderAtServer: !schuebe.isEmpty
        )
    }

    /// Wie der Kern, nur ohne Datenbank.
    private func gefiltert(_ zeilen: [ThreadSummary], _ filter: ListFilter, _ sortierung: RustyMailKern.SortOrder) -> [ThreadSummary] {
        let passend = zeilen.filter { zeile in
            switch filter {
            case .all: true
            case .unread: zeile.unread
            case .flagged: zeile.flagged
            case .withAttachment: zeile.hasAttachment
            }
        }
        return sortierung == .oldestFirst ? passend.reversed() : passend
    }

    /// Ob eine Frage nach der Liste gerade angehalten ist.
    var haelt: Bool { angehalten != nil }

    func weiterlesen() {
        angehalten?.resume()
        angehalten = nil
    }

    func sortierung(ordnerId: String) async throws -> RustyMailKern.SortOrder {
        try ruf("sortierung")
        return sortierungen[ordnerId] ?? .newestFirst
    }

    func sortierungSetzen(ordnerId: String, sortierung: RustyMailKern.SortOrder) async throws {
        try ruf("sortierungSetzen")
        sortierungen[ordnerId] = sortierung
    }

    func beobachten(kontoId: String) async throws -> any WatchProtocol {
        try ruf("beobachten")
        throw CoreError.NotYetBuilt(what: "Beobachtung in der Attrappe")
    }

    func gespraech(ordnerId: String, threadId: String) async throws -> [MessageInfo] {
        try ruf("gespraech")
        return nachrichtenJeGespraech[threadId] ?? []
    }

    func gelesenSetzen(ordnerId: String, threadId: String, gelesen: Bool) async throws {
        try ruf("gelesenSetzen:\(gelesen)")
    }

    func nachrichtenGelesenSetzen(ordnerId: String, threadId: String, nachrichtIds: [String], gelesen: Bool) async throws {
        try ruf("nachrichtenGelesenSetzen:\(nachrichtIds.joined(separator: ",")):\(gelesen)")
    }

    func markieren(ordnerId: String, threadId: String, markiert: Bool) async throws {
        try ruf("markieren:\(markiert)")
    }

    func inlineBild(nachrichtId: String, contentId: String) async throws -> AttachmentContent {
        try ruf("inlineBild:\(contentId)")
        return AttachmentContent(fileName: "bild.png", mediaType: "image/png", content: Data([1, 2, 3]))
    }

    func fremdesBild(adresse: String) async throws -> AttachmentContent {
        try ruf("fremdesBild")
        return AttachmentContent(fileName: "x", mediaType: "text/html", content: Data())
    }

    // MARK: Images, attachments, signature kind (#11776)

    /// Sender → approved, like the core's `bilderfreigaben`.
    var imageApprovals: Set<String> = []
    /// Message → what `bilderstand` reports for it; missing ones: no approval.
    var imageStates: [String: RemoteContentState] = [:]
    /// What `entwurfAnhaengen` received, call by call.
    private(set) var attached: [[DraftFile]] = []
    var draftAttachments: [AttachmentInfo] = []

    func anhang(anhangId: String) async throws -> AttachmentContent {
        try ruf("anhang:\(anhangId)")
        return AttachmentContent(fileName: "rechnung.pdf", mediaType: "application/pdf", content: Data("%PDF".utf8))
    }

    func bilderstand(nachrichtIds: [String]) async throws -> [RemoteContentState] {
        try ruf("bilderstand")
        return nachrichtIds.map { id in
            imageStates[id] ?? RemoteContentState(localId: id, sender: "", permission: .notAllowed)
        }
    }

    func bilderfreigabeSetzen(absender: String) async throws {
        try ruf("bilderfreigabeSetzen:\(absender)")
        imageApprovals.insert(absender.lowercased())
    }

    func bilderfreigabeEntfernen(absender: String) async throws {
        try ruf("bilderfreigabeEntfernen:\(absender)")
        imageApprovals.remove(absender.lowercased())
    }

    func bilderfreigaben() async throws -> [String] {
        try ruf("bilderfreigaben")
        return imageApprovals.sorted()
    }

    func entwurfAnhaengen(entwurfId: String, dateien: [DraftFile]) async throws -> [AttachmentInfo] {
        try ruf("entwurfAnhaengen")
        attached.append(dateien)
        draftAttachments += dateien.enumerated().map { offset, datei in
            AttachmentInfo(
                id: "\(entwurfId)/\(draftAttachments.count + offset)", fileName: datei.fileName,
                mediaType: datei.mediaType ?? "application/octet-stream", size: UInt64(datei.content.count),
                inline: false, contentId: nil
            )
        }
        return draftAttachments
    }

    func entwurfAnhangEntfernen(entwurfId: String, anhangId: String) async throws -> [AttachmentInfo] {
        try ruf("entwurfAnhangEntfernen:\(anhangId)")
        draftAttachments.removeAll { $0.id == anhangId }
        return draftAttachments
    }

    func signaturArtSetzen(kontoId: String, art: SignatureKind) async throws -> Signature {
        try ruf("signaturArtSetzen:\(art)")
        let stand = try await signatur(kontoId: kontoId)
        let neu = Signature(
            kind: art, text: stand.text, html: stand.html, images: stand.images, textVersion: stand.textVersion,
            remoteImages: stand.remoteImages, hints: []
        )
        signaturStand = neu
        return neu
    }

    /// Wie der Kern: Was umzieht, fehlt danach im Ordner.
    private func umziehen(_ ordnerId: String, _ threadIds: [String]) -> MoveReceipt {
        zeilenJeOrdner[ordnerId]?.removeAll { threadIds.contains($0.threadId) }
        return verschiebung
    }

    func gespraecheWegraeumen(ordnerId: String, threadIds: [String], ziel: FolderRole) async throws -> MoveReceipt {
        if moveHolds {
            moveHolds = false
            await withCheckedContinuation { heldMove = $0 }
        }
        try ruf("wegraeumen:\(ziel)")
        return umziehen(ordnerId, threadIds)
    }

    func gespraecheVerschieben(ordnerId: String, threadIds: [String], nachOrdnerId: String) async throws -> MoveReceipt {
        try ruf("verschieben:\(nachOrdnerId)")
        return umziehen(ordnerId, threadIds)
    }

    func schlummern(ordnerId: String, threadIds: [String], bis: Int64) async throws -> MoveReceipt {
        try ruf("schlummern")
        return umziehen(ordnerId, threadIds)
    }

    func verschiebenRueckgaengig(verschiebung: MoveReceipt) async throws {
        try ruf("rueckgaengig")
    }

    func retryMove(refused: RefusedMoves) async throws {
        try ruf("retryMove:\(refused.localIds.joined(separator: ","))")
    }

    var trash = TrashContents(folderId: "k/Trash", count: 0, serverIds: [], uidvalidity: nil)
    var emptied = EmptiedTrash(total: 0, left: 0, reason: nil)

    func trashContents(folderId: String) async throws -> TrashContents {
        try ruf("trashContents:\(folderId)")
        return trash
    }

    func emptyTrash(contents: TrashContents) async throws -> EmptiedTrash {
        try ruf("emptyTrash:\(contents.serverIds.joined(separator: ","))")
        return emptied
    }

    func schreibvorlage(kontoId: String, art: ComposeKind, bezugNachrichtId: String?) async throws -> ComposeTemplate {
        try ruf("schreibvorlage")
        guard let vorlage else { throw CoreError.NotFound(what: "Vorlage") }
        return vorlage
    }

    func entwuerfe(ordnerId: String) async throws -> [ThreadSummary] {
        try ruf("entwuerfe")
        return zeilenJeOrdner[ordnerId] ?? []
    }

    func entwuerfeAbgleichen(kontoId: String) async throws {
        try ruf("entwuerfeAbgleichen")
    }

    func entwurfOeffnen(ordnerId: String, schluessel: String) async throws -> Draft {
        try ruf("entwurfOeffnen")
        guard let entwurf else { throw CoreError.NotFound(what: schluessel) }
        return entwurf
    }

    func entwurfSpeichern(entwurfId: String, stand: Int64, inhalt: DraftContent) async throws -> [AttachmentInfo] {
        try ruf("entwurfSpeichern")
        gespeichert.append((stand, inhalt))
        return draftAttachments
    }

    func entwurfBilderAblegen(entwurfId: String, bilder: [ComposeImage]) async throws {
        try ruf("entwurfBilderAblegen")
        abgelegteBilder.append(bilder)
    }

    func entwurfVerwerfen(entwurfId: String) async throws {
        try ruf("entwurfVerwerfen")
    }

    func entwurfSenden(entwurfId: String) async throws {
        try ruf("entwurfSenden")
    }

    func entwurfVersandKlaeren(entwurfId: String, gesendet: Bool) async throws {
        try ruf("versandKlaeren:\(gesendet)")
    }

    func suchen(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> SearchResult {
        try ruf("suchen")
        return suche(abfrage)
    }

    func suchenAufServer(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> SearchResult {
        try ruf("suchenAufServer")
        return serversuche(abfrage)
    }

    func sucheNachtragen(anzahl: UInt32) async throws -> UInt32 {
        try ruf("sucheNachtragen")
        return 0
    }

    // MARK: The assistant (#11776)

    var assistantSource: AssistantSource = .off
    var assistantKey = false
    var consents: [String: Int64] = [:]
    var ollamaModels: [String] = []
    /// What summarizing answers, or how it fails.
    var summary = "Kurz gesagt."
    var summaryFailure: AssistantError?
    var situation = AssistantState(summary: nil, response: nil, folder: nil)

    func assistentEinstellung() async throws -> AssistantSource {
        try ruf("assistentEinstellung")
        return assistantSource
    }

    /// Like the core: another target revokes every consent.
    func assistentEinstellen(quelle: AssistantSource) async throws -> AssistantSource {
        try ruf("assistentEinstellen")
        if target(assistantSource) != target(quelle) { consents = [:] }
        assistantSource = quelle
        return quelle
    }

    private func target(_ quelle: AssistantSource) -> String? {
        switch quelle {
        case .off: nil
        case .anthropic: "anthropic"
        case .claudeSubscription: "claude_abo"
        case let .ollama(adresse, _): "ollama \(adresse)"
        }
    }

    func assistentOllamaPruefen(adresse: String) async throws -> OllamaAddressInfo {
        try ruf("assistentOllamaPruefen")
        return OllamaAddressInfo(address: adresse.trimmingCharacters(in: .whitespaces), hint: nil)
    }

    func assistentOllamaModelle(adresse: String) async throws -> [String] {
        try ruf("assistentOllamaModelle")
        return ollamaModels
    }

    func assistentSchluesselSetzen(schluessel: String) async throws {
        try ruf("assistentSchluesselSetzen")
        assistantKey = true
    }

    func assistentSchluesselLoeschen() async throws {
        try ruf("assistentSchluesselLoeschen")
        assistantKey = false
    }

    func assistentSchluesselVorhanden() async throws -> Bool {
        try ruf("assistentSchluesselVorhanden")
        return assistantKey
    }

    func assistentEinwilligung(kontoId: String) async throws -> Int64? {
        try ruf("assistentEinwilligung")
        return consents[kontoId]
    }

    func assistentEinwilligen(kontoId: String, ja: Bool) async throws -> Int64? {
        try ruf("assistentEinwilligen:\(ja)")
        consents[kontoId] = ja ? 1_766_400_000_000 : nil
        return consents[kontoId]
    }

    func assistentZusammenfassen(ordnerId: String, threadId: String) async throws -> String {
        try ruf("assistentZusammenfassen")
        if let summaryFailure { throw summaryFailure }
        return summary
    }

    /// What the other four answer, or how they fail.
    var suggestedReply = "Gern am [Datum]."
    var suggestedFolder: FolderSuggestion?
    var assistantFailure: AssistantError?
    var revise: @Sendable (String) -> String = { $0 }
    /// Holds the next answer back until `answer()`.
    var holdAnswer = false
    private var held: CheckedContinuation<Void, Never>?
    /// The own text that went out, with the account and the direction.
    private(set) var sentTexts: [String] = []

    func answer() {
        held?.resume()
        held = nil
    }

    private func answering(_ name: String) async throws {
        try ruf(name)
        if holdAnswer {
            holdAnswer = false
            await withCheckedContinuation { held = $0 }
        }
        if let assistantFailure { throw assistantFailure }
    }

    func assistentAntwortVorschlagen(ordnerId: String, threadId: String, nachrichtId: String) async throws -> String {
        try await answering("assistentAntwortVorschlagen \(nachrichtId)")
        return suggestedReply
    }

    /// What a revision answers; its calls are `revisions`.
    var revisedReply = "Montag?"
    private(set) var revisions: [[String]] = []

    func assistentAntwortUeberarbeiten(
        ordnerId: String, threadId: String, nachrichtId: String, entwurf: String, anweisungen: [String]
    ) async throws -> String {
        revisions.append([nachrichtId, entwurf] + anweisungen)
        try await answering("assistentAntwortUeberarbeiten \(nachrichtId)")
        return revisedReply
    }

    func assistentOrdnerVorschlagen(ordnerId: String, threadId: String) async throws -> FolderSuggestion? {
        try await answering("assistentOrdnerVorschlagen")
        return suggestedFolder
    }

    func assistentRechtschreibung(kontoId: String, text: String) async throws -> String {
        sentTexts.append("\(kontoId): \(text)")
        try await answering("assistentRechtschreibung")
        return revise(text)
    }

    func assistentUmformulieren(kontoId: String, text: String, ton: Tone) async throws -> String {
        sentTexts.append("\(kontoId) \(ton): \(text)")
        try await answering("assistentUmformulieren")
        return revise(text)
    }

    func assistentLage(ordnerId: String, threadId: String) async throws -> AssistantState {
        try ruf("assistentLage")
        return situation
    }

    func assistentLageVergessen(ordnerId: String, threadId: String) async throws {
        try ruf("assistentLageVergessen")
        situation = AssistantState(summary: nil, response: nil, folder: nil)
    }
}

/// Eine Frage nach der Mailliste.
struct Listenfrage: Equatable {
    var filter = ListFilter.all
    var sortierung = RustyMailKern.SortOrder.newestFirst
    var marke: String?
    var anzahl = PostfachModell.seite
}

/// Eine Quelle, die immer dieselbe Attrappe liefert.
struct FesteQuelle: KernQuelle {
    let attrappe: Attrappe

    func kern() async throws -> any KernDienst {
        attrappe
    }
}

// MARK: Bausteine

func zeile(_ id: String, betreff: String = "Betreff", am: Int64 = 1_000, ungelesen: Bool = false, markiert: Bool = false, anhang: Bool = false) -> ThreadSummary {
    ThreadSummary(
        threadId: id, subject: betreff, participants: ["Anna"], preview: "", lastMessageAt: am,
        count: 1, unread: ungelesen, flagged: markiert, hasAttachment: anhang, snoozedUntil: nil
    )
}

func ordner(_ id: String, _ rolle: FolderRole, _ name: String) -> FolderInfo {
    FolderInfo(id: id, path: name, label: name, role: rolle, total: 0, unread: 0)
}

func konto(_ id: String, gesundheit: Health = .good) -> AccountInfo {
    AccountInfo(id: id, label: "\(id)@example.org", address: "\(id)@example.org", senderName: nil, health: gesundheit, unread: 0, area: .private)
}

func nachricht(_ id: String, ungelesen: Bool = false, koerper: Body = .text(content: "Hallo")) -> MessageInfo {
    MessageInfo(
        id: id, threadId: "t", subject: "Betreff", from: Address(name: "Anna", address: "anna@example.org"),
        to: [], cc: [], bcc: [], sentAt: 0, unread: ungelesen, body: koerper, attachments: []
    )
}

func inhalt(art: ComposeKind = .new, an: String = "", betreff: String = "", text: String = "") -> DraftContent {
    DraftContent(accountId: "k", kind: art, referenceLocalId: nil, to: an, cc: "", bcc: "", subject: betreff, text: text, withSignature: false, document: nil)
}

/// Lässt den Hauptakteur laufen, bis geplante Aufgaben dran waren.
@MainActor
func bisRuhig(_ runden: Int = 20) async {
    for _ in 0..<runden {
        await Task.yield()
        try? await Task.sleep(for: .milliseconds(5))
    }
}
