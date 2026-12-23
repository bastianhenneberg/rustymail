@preconcurrency import RustyMailKern

/// Was die Bildschirme vom Kern brauchen. Auf dem Gerät ``HintergrundKern``,
/// in den Tests eine Attrappe ohne Rust-Bibliothek.
///
/// Bewusst eine eigene Liste statt `KernProtocol`: Eine Kernfunktion, die die
/// App benutzt, steht hier und in ``HintergrundKern`` — wer sie dort vergisst,
/// bekommt keinen Bau, statt eines Aufrufs auf dem Hauptthread.
protocol KernDienst: Sendable {
    func konten() async throws -> [KontoAnsicht]
    func kontoAnlegen(entwurf: Kontoentwurf) async throws -> String
    func kontoBearbeiten(kontoId: String, aenderung: Kontoaenderung) async throws
    func kontoEinstellungen(kontoId: String) async throws -> Kontoeinstellungen
    func kontoEntfernen(kontoId: String) async throws
    func entwurfPruefen(entwurf: Kontoentwurf, kontoId: String?) async throws -> Gesundheit
    func signaturSetzen(kontoId: String, signatur: String?) async throws
    func signatur(kontoId: String) async throws -> Signatur
    func htmlSignaturSetzen(kontoId: String, html: String) async throws -> Signatur
    func signaturDokumentSetzen(kontoId: String, dokument: Schreibdokument, bilder: [Bild]) async throws -> Signatur
    func signaturBilderUebernehmen(kontoId: String) async throws -> Signatur
    func signaturArtSetzen(kontoId: String, art: Signaturart) async throws -> Signatur
    func schreibweise(kontoId: String) async throws -> Bool
    func schreibweiseSetzen(kontoId: String, formatiert: Bool) async throws
    func anmeldungBeginnen(anbieter: Anbieter, umleitung: String, kontoId: String?) async throws -> Browseranmeldung
    func anmeldungAbschliessen(rueckkehr: String) async throws -> Angemeldet

    func ordner(kontoId: String) async throws -> [OrdnerAnsicht]
    func ungelesenZaehlen(kontoId: String) async throws -> [String: UInt32]
    func abgleichen(ordnerId: String) async throws
    func aeltereNachholen(ordnerId: String) async throws -> Nachgeholt
    func gesendetAbgleichen(kontoId: String) async throws -> Bool
    func vorladen(ordnerId: String, anzahl: UInt32) async throws -> UInt32
    func gespraechsliste(ordnerId: String, filter: Listenfilter, marke: String?, anzahl: UInt32, behalten: String?) async throws -> ThreadSeite
    func sortierung(ordnerId: String) async throws -> Sortierung
    func sortierungSetzen(ordnerId: String, sortierung: Sortierung) async throws
    func beobachten(kontoId: String) async throws -> any BeobachtungProtocol

    func gespraech(ordnerId: String, threadId: String) async throws -> [NachrichtAnsicht]
    func gelesenSetzen(ordnerId: String, threadId: String, gelesen: Bool) async throws
    func nachrichtenGelesenSetzen(ordnerId: String, threadId: String, nachrichtIds: [String], gelesen: Bool) async throws
    func markieren(ordnerId: String, threadId: String, markiert: Bool) async throws
    func inlineBild(nachrichtId: String, contentId: String) async throws -> Anhanginhalt
    func fremdesBild(adresse: String) async throws -> Anhanginhalt
    func anhang(anhangId: String) async throws -> Anhanginhalt
    func bilderstand(nachrichtIds: [String]) async throws -> [Bilderstand]
    func bilderfreigabeSetzen(absender: String) async throws
    func bilderfreigabeEntfernen(absender: String) async throws
    func bilderfreigaben() async throws -> [String]

    // The assistant (#11776): one source for every account, consent per account.
    func assistentEinstellung() async throws -> Assistentquelle
    func assistentEinstellen(quelle: Assistentquelle) async throws -> Assistentquelle
    func assistentOllamaPruefen(adresse: String) async throws -> Ollamaangabe
    func assistentOllamaModelle(adresse: String) async throws -> [String]
    func assistentSchluesselSetzen(schluessel: String) async throws
    func assistentSchluesselLoeschen() async throws
    func assistentSchluesselVorhanden() async throws -> Bool
    func assistentEinwilligung(kontoId: String) async throws -> Int64?
    func assistentEinwilligen(kontoId: String, ja: Bool) async throws -> Int64?
    func assistentZusammenfassen(ordnerId: String, threadId: String) async throws -> String
    func assistentLage(ordnerId: String, threadId: String) async throws -> Assistentlage
    func assistentLageVergessen(ordnerId: String, threadId: String) async throws

    func gespraecheWegraeumen(ordnerId: String, threadIds: [String], ziel: Ordnerrolle) async throws -> Verschiebung
    func gespraecheVerschieben(ordnerId: String, threadIds: [String], nachOrdnerId: String) async throws -> Verschiebung
    func schlummern(ordnerId: String, threadIds: [String], bis: Int64) async throws -> Verschiebung
    func verschiebenRueckgaengig(verschiebung: Verschiebung) async throws

    func schreibvorlage(kontoId: String, art: Schreibart, bezugNachrichtId: String?) async throws -> Schreibvorlage
    func entwuerfe(ordnerId: String) async throws -> [ThreadZeile]
    func entwuerfeAbgleichen(kontoId: String) async throws
    func entwurfOeffnen(ordnerId: String, schluessel: String) async throws -> Entwurf
    func entwurfSpeichern(entwurfId: String, stand: Int64, inhalt: Entwurfsinhalt) async throws -> [AnhangAnsicht]
    func entwurfBilderAblegen(entwurfId: String, bilder: [Bild]) async throws
    func entwurfAnhaengen(entwurfId: String, dateien: [Datei]) async throws -> [AnhangAnsicht]
    func entwurfAnhangEntfernen(entwurfId: String, anhangId: String) async throws -> [AnhangAnsicht]
    func entwurfVerwerfen(entwurfId: String) async throws
    func entwurfSenden(entwurfId: String) async throws
    func entwurfVersandKlaeren(entwurfId: String, gesendet: Bool) async throws

    func suchen(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> Suchergebnis
    func suchenAufServer(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> Suchergebnis
    func sucheNachtragen(anzahl: UInt32) async throws -> UInt32
}
