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
    private let kern: Kern

    init(_ kern: Kern) {
        self.kern = kern
    }

    @concurrent func konten() async throws -> [KontoAnsicht] {
        try await kern.konten()
    }

    @concurrent func kontoAnlegen(entwurf: Kontoentwurf) async throws -> String {
        try await kern.kontoAnlegen(entwurf: entwurf)
    }

    @concurrent func kontoBearbeiten(kontoId: String, aenderung: Kontoaenderung) async throws {
        try await kern.kontoBearbeiten(kontoId: kontoId, aenderung: aenderung)
    }

    @concurrent func kontoEinstellungen(kontoId: String) async throws -> Kontoeinstellungen {
        try await kern.kontoEinstellungen(kontoId: kontoId)
    }

    @concurrent func kontoEntfernen(kontoId: String) async throws {
        try await kern.kontoEntfernen(kontoId: kontoId)
    }

    @concurrent func entwurfPruefen(entwurf: Kontoentwurf, kontoId: String?) async throws -> Gesundheit {
        try await kern.entwurfPruefen(entwurf: entwurf, kontoId: kontoId)
    }

    @concurrent func signaturSetzen(kontoId: String, signatur: String?) async throws {
        try await kern.signaturSetzen(kontoId: kontoId, signatur: signatur)
    }

    @concurrent func signatur(kontoId: String) async throws -> Signatur {
        try await kern.signatur(kontoId: kontoId)
    }

    @concurrent func htmlSignaturSetzen(kontoId: String, html: String) async throws -> Signatur {
        try await kern.htmlSignaturSetzen(kontoId: kontoId, html: html)
    }

    @concurrent func signaturDokumentSetzen(kontoId: String, dokument: Schreibdokument, bilder: [Bild]) async throws -> Signatur {
        try await kern.signaturDokumentSetzen(kontoId: kontoId, dokument: dokument, bilder: bilder)
    }

    @concurrent func signaturBilderUebernehmen(kontoId: String) async throws -> Signatur {
        try await kern.signaturBilderUebernehmen(kontoId: kontoId)
    }

    @concurrent func schreibweise(kontoId: String) async throws -> Bool {
        try await kern.schreibweise(kontoId: kontoId)
    }

    @concurrent func schreibweiseSetzen(kontoId: String, formatiert: Bool) async throws {
        try await kern.schreibweiseSetzen(kontoId: kontoId, formatiert: formatiert)
    }

    @concurrent func entwurfBilderAblegen(entwurfId: String, bilder: [Bild]) async throws {
        try await kern.entwurfBilderAblegen(entwurfId: entwurfId, bilder: bilder)
    }

    @concurrent func anmeldungBeginnen(anbieter: Anbieter, umleitung: String, kontoId: String?) async throws -> Browseranmeldung {
        try await kern.anmeldungBeginnen(anbieter: anbieter, umleitung: umleitung, kontoId: kontoId)
    }

    @concurrent func anmeldungAbschliessen(rueckkehr: String) async throws -> Angemeldet {
        try await kern.anmeldungAbschliessen(rueckkehr: rueckkehr)
    }

    @concurrent func ordner(kontoId: String) async throws -> [OrdnerAnsicht] {
        try await kern.ordner(kontoId: kontoId)
    }

    @concurrent func ungelesenZaehlen(kontoId: String) async throws -> [String: UInt32] {
        try await kern.ungelesenZaehlen(kontoId: kontoId)
    }

    @concurrent func abgleichen(ordnerId: String) async throws {
        try await kern.abgleichen(ordnerId: ordnerId)
    }

    @concurrent func aeltereNachholen(ordnerId: String) async throws -> Nachgeholt {
        try await kern.aeltereNachholen(ordnerId: ordnerId)
    }

    @concurrent func gesendetAbgleichen(kontoId: String) async throws -> Bool {
        try await kern.gesendetAbgleichen(kontoId: kontoId)
    }

    @concurrent func vorladen(ordnerId: String, anzahl: UInt32) async throws -> UInt32 {
        try await kern.vorladen(ordnerId: ordnerId, anzahl: anzahl)
    }

    @concurrent func gespraechsliste(ordnerId: String, filter: Listenfilter, marke: String?, anzahl: UInt32, behalten: String?) async throws -> ThreadSeite {
        try await kern.gespraechsliste(ordnerId: ordnerId, filter: filter, marke: marke, anzahl: anzahl, behalten: behalten)
    }

    @concurrent func sortierung(ordnerId: String) async throws -> Sortierung {
        try await kern.sortierung(ordnerId: ordnerId)
    }

    @concurrent func sortierungSetzen(ordnerId: String, sortierung: Sortierung) async throws {
        try await kern.sortierungSetzen(ordnerId: ordnerId, sortierung: sortierung)
    }

    @concurrent func beobachten(kontoId: String) async throws -> any BeobachtungProtocol {
        try await kern.beobachten(kontoId: kontoId)
    }

    @concurrent func gespraech(ordnerId: String, threadId: String) async throws -> [NachrichtAnsicht] {
        try await kern.gespraech(ordnerId: ordnerId, threadId: threadId)
    }

    @concurrent func gelesenSetzen(ordnerId: String, threadId: String, gelesen: Bool) async throws {
        try await kern.gelesenSetzen(ordnerId: ordnerId, threadId: threadId, gelesen: gelesen)
    }

    @concurrent func nachrichtenGelesenSetzen(ordnerId: String, threadId: String, nachrichtIds: [String], gelesen: Bool) async throws {
        try await kern.nachrichtenGelesenSetzen(ordnerId: ordnerId, threadId: threadId, nachrichtIds: nachrichtIds, gelesen: gelesen)
    }

    @concurrent func markieren(ordnerId: String, threadId: String, markiert: Bool) async throws {
        try await kern.markieren(ordnerId: ordnerId, threadId: threadId, markiert: markiert)
    }

    @concurrent func inlineBild(nachrichtId: String, contentId: String) async throws -> Anhanginhalt {
        try await kern.inlineBild(nachrichtId: nachrichtId, contentId: contentId)
    }

    @concurrent func fremdesBild(adresse: String) async throws -> Anhanginhalt {
        try await kern.fremdesBild(adresse: adresse)
    }

    @concurrent func anhang(anhangId: String) async throws -> Anhanginhalt {
        try await kern.anhang(anhangId: anhangId)
    }

    @concurrent func bilderstand(nachrichtIds: [String]) async throws -> [Bilderstand] {
        try await kern.bilderstand(nachrichtIds: nachrichtIds)
    }

    @concurrent func bilderfreigabeSetzen(absender: String) async throws {
        try await kern.bilderfreigabeSetzen(absender: absender)
    }

    @concurrent func bilderfreigabeEntfernen(absender: String) async throws {
        try await kern.bilderfreigabeEntfernen(absender: absender)
    }

    @concurrent func bilderfreigaben() async throws -> [String] {
        try await kern.bilderfreigaben()
    }

    @concurrent func entwurfAnhaengen(entwurfId: String, dateien: [Datei]) async throws -> [AnhangAnsicht] {
        try await kern.entwurfAnhaengen(entwurfId: entwurfId, dateien: dateien)
    }

    @concurrent func entwurfAnhangEntfernen(entwurfId: String, anhangId: String) async throws -> [AnhangAnsicht] {
        try await kern.entwurfAnhangEntfernen(entwurfId: entwurfId, anhangId: anhangId)
    }

    @concurrent func signaturArtSetzen(kontoId: String, art: Signaturart) async throws -> Signatur {
        try await kern.signaturArtSetzen(kontoId: kontoId, art: art)
    }

    @concurrent func gespraecheWegraeumen(ordnerId: String, threadIds: [String], ziel: Ordnerrolle) async throws -> Verschiebung {
        try await kern.gespraecheWegraeumen(ordnerId: ordnerId, threadIds: threadIds, ziel: ziel)
    }

    @concurrent func gespraecheVerschieben(ordnerId: String, threadIds: [String], nachOrdnerId: String) async throws -> Verschiebung {
        try await kern.gespraecheVerschieben(ordnerId: ordnerId, threadIds: threadIds, nachOrdnerId: nachOrdnerId)
    }

    @concurrent func schlummern(ordnerId: String, threadIds: [String], bis: Int64) async throws -> Verschiebung {
        try await kern.schlummern(ordnerId: ordnerId, threadIds: threadIds, bis: bis)
    }

    @concurrent func verschiebenRueckgaengig(verschiebung: Verschiebung) async throws {
        try await kern.verschiebenRueckgaengig(verschiebung: verschiebung)
    }

    @concurrent func schreibvorlage(kontoId: String, art: Schreibart, bezugNachrichtId: String?) async throws -> Schreibvorlage {
        try await kern.schreibvorlage(kontoId: kontoId, art: art, bezugNachrichtId: bezugNachrichtId)
    }

    @concurrent func entwuerfe(ordnerId: String) async throws -> [ThreadZeile] {
        try await kern.entwuerfe(ordnerId: ordnerId)
    }

    @concurrent func entwuerfeAbgleichen(kontoId: String) async throws {
        try await kern.entwuerfeAbgleichen(kontoId: kontoId)
    }

    @concurrent func entwurfOeffnen(ordnerId: String, schluessel: String) async throws -> Entwurf {
        try await kern.entwurfOeffnen(ordnerId: ordnerId, schluessel: schluessel)
    }

    @concurrent func entwurfSpeichern(entwurfId: String, stand: Int64, inhalt: Entwurfsinhalt) async throws -> [AnhangAnsicht] {
        try await kern.entwurfSpeichern(entwurfId: entwurfId, stand: stand, inhalt: inhalt)
    }

    @concurrent func entwurfVerwerfen(entwurfId: String) async throws {
        try await kern.entwurfVerwerfen(entwurfId: entwurfId)
    }

    @concurrent func entwurfSenden(entwurfId: String) async throws {
        try await kern.entwurfSenden(entwurfId: entwurfId)
    }

    @concurrent func entwurfVersandKlaeren(entwurfId: String, gesendet: Bool) async throws {
        try await kern.entwurfVersandKlaeren(entwurfId: entwurfId, gesendet: gesendet)
    }

    @concurrent func suchen(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> Suchergebnis {
        try await kern.suchen(kontoId: kontoId, abfrage: abfrage, anzahl: anzahl)
    }

    @concurrent func suchenAufServer(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> Suchergebnis {
        try await kern.suchenAufServer(kontoId: kontoId, abfrage: abfrage, anzahl: anzahl)
    }

    @concurrent func sucheNachtragen(anzahl: UInt32) async throws -> UInt32 {
        try await kern.sucheNachtragen(anzahl: anzahl)
    }

    // MARK: The assistant (#11776)

    // Most of these are synchronous in the core (SQLite, the Keychain vault):
    // `@concurrent` keeps them off the main thread all the same.

    @concurrent func assistentEinstellung() async throws -> Assistentquelle {
        try kern.assistentEinstellung()
    }

    @concurrent func assistentEinstellen(quelle: Assistentquelle) async throws -> Assistentquelle {
        try kern.assistentEinstellen(quelle: quelle)
    }

    @concurrent func assistentOllamaPruefen(adresse: String) async throws -> Ollamaangabe {
        try kern.assistentOllamaPruefen(adresse: adresse)
    }

    @concurrent func assistentOllamaModelle(adresse: String) async throws -> [String] {
        try await kern.assistentOllamaModelle(adresse: adresse)
    }

    @concurrent func assistentSchluesselSetzen(schluessel: String) async throws {
        try kern.assistentSchluesselSetzen(schluessel: schluessel)
    }

    @concurrent func assistentSchluesselLoeschen() async throws {
        try kern.assistentSchluesselLoeschen()
    }

    @concurrent func assistentSchluesselVorhanden() async throws -> Bool {
        try kern.assistentSchluesselVorhanden()
    }

    @concurrent func assistentEinwilligung(kontoId: String) async throws -> Int64? {
        try kern.assistentEinwilligung(kontoId: kontoId)
    }

    @concurrent func assistentEinwilligen(kontoId: String, ja: Bool) async throws -> Int64? {
        try kern.assistentEinwilligen(kontoId: kontoId, ja: ja)
    }

    @concurrent func assistentZusammenfassen(ordnerId: String, threadId: String) async throws -> String {
        try await kern.assistentZusammenfassen(ordnerId: ordnerId, threadId: threadId)
    }

    @concurrent func assistentLage(ordnerId: String, threadId: String) async throws -> Assistentlage {
        try kern.assistentLage(ordnerId: ordnerId, threadId: threadId)
    }

    @concurrent func assistentLageVergessen(ordnerId: String, threadId: String) async throws {
        try kern.assistentLageVergessen(ordnerId: ordnerId, threadId: threadId)
    }
}
