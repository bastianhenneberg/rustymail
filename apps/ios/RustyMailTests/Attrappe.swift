import Foundation
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Der Kern ohne Rust: was die Tests hineinlegen, kommt heraus; was die
/// Bildschirme rufen, steht in `aufrufe`. Ein Akteur, weil die Modelle ihn
/// abseits des Hauptakteurs rufen.
actor Attrappe: KernDienst {
    var kontenListe: [KontoAnsicht] = []
    var ordnerJeKonto: [String: [OrdnerAnsicht]] = [:]
    var zeilenJeOrdner: [String: [ThreadZeile]] = [:]
    /// Was erst `abgleichen` in den Ordner holt.
    var beimServer: [String: [ThreadZeile]] = [:]
    var weitereMarke: String?
    var folgeseite: [ThreadZeile] = []
    var aeltereBeimServer = false
    /// Blättert wie der Kern durch `zeilenJeOrdner`: Die Marke ist die Stelle, dahinter `markenart`.
    var seitenweise = false
    var markenart = "a"
    /// Was jedes `aeltereNachholen` der Reihe nach in den Ordner holt.
    var schuebe: [[ThreadZeile]] = []
    /// Hält das nächste Nachholen an, bis `weiterholen` kommt.
    var nachholenAnhalten = false
    private var angehaltenesNachholen: CheckedContinuation<Void, Never>?
    /// Was `sortierungSetzen` je Ordner gemerkt hat.
    var sortierungen: [String: Sortierung] = [:]
    /// Jede Frage nach der Liste, mit der Sortierung, die dabei galt.
    private(set) var gefragt: [Listenfrage] = []
    /// Hält die nächste Frage nach der Liste an, bis `weiterlesen` kommt.
    var listeAnhalten = false
    private var angehalten: CheckedContinuation<Void, Never>?
    var nachrichtenJeGespraech: [String: [NachrichtAnsicht]] = [:]
    var befund: Gesundheit = .gut
    var vorlage: Schreibvorlage?
    var entwurf: Entwurf?
    var verschiebung = Verschiebung(
        vonOrdnerId: "k/INBOX", nachOrdnerId: "k/Archiv", gespraeche: 1, messageIds: ["<a@b>"],
        ohneKennung: 0, schluesselwort: nil, geschlummert: false
    )
    var suche: @Sendable (String) -> Suchergebnis = { Suchergebnis(abfrage: $0, treffer: [], nurLokal: true, nichtDurchsucht: []) }
    var serversuche: @Sendable (String) -> Suchergebnis = { Suchergebnis(abfrage: $0, treffer: [], nurLokal: false, nichtDurchsucht: []) }
    var einstellungen: Kontoeinstellungen?
    var ungelesen: [String: UInt32] = [:]
    /// Ob der Kern den Ordner „Gesendet“ schon kennt.
    var gesendetBekannt = true
    /// Wie viele Mails `vorladen` geholt haben will.
    var vorgeladen: UInt32 = 0
    /// Methodenname → Fehler, den sie wirft.
    var fehler: [String: Fehler] = [:]
    private(set) var aufrufe: [String] = []
    private(set) var gespeichert: [(stand: Int64, inhalt: Entwurfsinhalt)] = []
    private(set) var angelegt: [Kontoentwurf] = []
    private(set) var signaturen: [String?] = []
    /// Was `signatur` liefert; ohne Angabe die Klartext-Signatur der Einstellungen.
    var signaturStand: Signatur?
    var formatiertSchreiben = true
    private(set) var signaturDokumente: [(dokument: Schreibdokument, bilder: [Bild])] = []
    private(set) var schreibweisen: [Bool] = []
    private(set) var abgelegteBilder: [[Bild]] = []
    private(set) var begonnen: [(anbieter: Anbieter, umleitung: String)] = []
    private(set) var abgeschlossen: [String] = []

    func aendern(_ aenderung: @Sendable (isolated Attrappe) -> Void) {
        aenderung(self)
    }

    private func ruf(_ name: String) throws {
        aufrufe.append(name)
        if let fehler = fehler[name] { throw fehler }
    }

    func konten() async throws -> [KontoAnsicht] {
        try ruf("konten")
        return kontenListe
    }

    func kontoAnlegen(entwurf: Kontoentwurf) async throws -> String {
        try ruf("kontoAnlegen")
        angelegt.append(entwurf)
        return "neu"
    }

    func kontoBearbeiten(kontoId: String, aenderung: Kontoaenderung) async throws {
        try ruf("kontoBearbeiten")
    }

    func kontoEinstellungen(kontoId: String) async throws -> Kontoeinstellungen {
        try ruf("kontoEinstellungen")
        guard let einstellungen else { throw Fehler.NichtGefunden(was: kontoId) }
        return einstellungen
    }

    func kontoEntfernen(kontoId: String) async throws {
        try ruf("kontoEntfernen")
    }

    func entwurfPruefen(entwurf: Kontoentwurf, kontoId: String?) async throws -> Gesundheit {
        try ruf("entwurfPruefen")
        return befund
    }

    func signaturSetzen(kontoId: String, signatur: String?) async throws {
        try ruf("signaturSetzen")
        signaturen.append(signatur)
    }

    func signatur(kontoId: String) async throws -> Signatur {
        try ruf("signatur")
        return signaturStand ?? Signatur(
            art: .text, text: einstellungen?.signatur, html: nil, bilder: [], textfassung: einstellungen?.signatur ?? "",
            fremdeBilder: 0, hinweise: []
        )
    }

    func htmlSignaturSetzen(kontoId: String, html: String) async throws -> Signatur {
        try ruf("htmlSignaturSetzen")
        let stand = Signatur(art: .html, text: nil, html: html, bilder: [], textfassung: "", fremdeBilder: 0, hinweise: ["Bereinigt."])
        signaturStand = stand
        return stand
    }

    func signaturDokumentSetzen(kontoId: String, dokument: Schreibdokument, bilder: [Bild]) async throws -> Signatur {
        try ruf("signaturDokumentSetzen")
        signaturDokumente.append((dokument, bilder))
        return Signatur(art: .html, text: nil, html: schreibdokumentAlsHtml(dokument: dokument), bilder: [], textfassung: "", fremdeBilder: 0, hinweise: [])
    }

    func signaturBilderUebernehmen(kontoId: String) async throws -> Signatur {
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

    func anmeldungBeginnen(anbieter: Anbieter, umleitung: String, kontoId: String?) async throws -> Browseranmeldung {
        try ruf("anmeldungBeginnen")
        begonnen.append((anbieter, umleitung))
        return Browseranmeldung(adresse: "https://anbieter.example/anmelden?state=z", kennung: "z")
    }

    func anmeldungAbschliessen(rueckkehr: String) async throws -> Angemeldet {
        try ruf("anmeldungAbschliessen")
        abgeschlossen.append(rueckkehr)
        return Angemeldet(kontoId: "neu", neu: true, gesundheit: .gut)
    }

    func ordner(kontoId: String) async throws -> [OrdnerAnsicht] {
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

    func aeltereNachholen(ordnerId: String) async throws -> Nachgeholt {
        try ruf("aeltereNachholen")
        if nachholenAnhalten {
            nachholenAnhalten = false
            await withCheckedContinuation { angehaltenesNachholen = $0 }
        }
        let schub = schuebe.isEmpty ? [] : schuebe.removeFirst()
        zeilenJeOrdner[ordnerId, default: []] += schub
        return Nachgeholt(neue: UInt32(schub.count), weitereBeimServer: !schuebe.isEmpty)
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

    func gespraechsliste(ordnerId: String, filter: Listenfilter, marke: String?, anzahl: UInt32, behalten: String?) async throws -> ThreadSeite {
        try ruf(marke == nil ? "gespraechsliste" : "gespraechsliste:\(marke ?? "")")
        let sortierung = sortierungen[ordnerId] ?? .neuesteZuerst
        gefragt.append(Listenfrage(filter: filter, sortierung: sortierung, marke: marke, anzahl: anzahl))
        let seite = if seitenweise {
            ausschnitt(gefiltert(zeilenJeOrdner[ordnerId] ?? [], filter, sortierung), marke, Int(anzahl))
        } else if marke != nil {
            ThreadSeite(zeilen: folgeseite, weitereMarke: nil)
        } else {
            ThreadSeite(
                zeilen: gefiltert(zeilenJeOrdner[ordnerId] ?? [], filter, sortierung),
                weitereMarke: weitereMarke, aeltereBeimServer: aeltereBeimServer
            )
        }
        if listeAnhalten {
            listeAnhalten = false
            await withCheckedContinuation { angehalten = $0 }
        }
        return seite
    }

    private func ausschnitt(_ zeilen: [ThreadZeile], _ marke: String?, _ anzahl: Int) -> ThreadSeite {
        let ab = marke.flatMap { Int($0.dropLast()) } ?? 0
        let bis = min(zeilen.count, ab + anzahl)
        return ThreadSeite(
            zeilen: Array(zeilen[ab..<bis]), weitereMarke: bis < zeilen.count ? "\(bis)\(markenart)" : nil,
            aeltereBeimServer: !schuebe.isEmpty
        )
    }

    /// Wie der Kern, nur ohne Datenbank.
    private func gefiltert(_ zeilen: [ThreadZeile], _ filter: Listenfilter, _ sortierung: Sortierung) -> [ThreadZeile] {
        let passend = zeilen.filter { zeile in
            switch filter {
            case .alle: true
            case .ungelesen: zeile.ungelesen
            case .markiert: zeile.markiert
            case .mitAnhang: zeile.hatAnhang
            }
        }
        return sortierung == .aeltesteZuerst ? passend.reversed() : passend
    }

    /// Ob eine Frage nach der Liste gerade angehalten ist.
    var haelt: Bool { angehalten != nil }

    func weiterlesen() {
        angehalten?.resume()
        angehalten = nil
    }

    func sortierung(ordnerId: String) async throws -> Sortierung {
        try ruf("sortierung")
        return sortierungen[ordnerId] ?? .neuesteZuerst
    }

    func sortierungSetzen(ordnerId: String, sortierung: Sortierung) async throws {
        try ruf("sortierungSetzen")
        sortierungen[ordnerId] = sortierung
    }

    func beobachten(kontoId: String) async throws -> any BeobachtungProtocol {
        try ruf("beobachten")
        throw Fehler.NochNichtGebaut(was: "Beobachtung in der Attrappe")
    }

    func gespraech(ordnerId: String, threadId: String) async throws -> [NachrichtAnsicht] {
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

    func inlineBild(nachrichtId: String, contentId: String) async throws -> Anhanginhalt {
        try ruf("inlineBild:\(contentId)")
        return Anhanginhalt(dateiname: "bild.png", medientyp: "image/png", inhalt: Data([1, 2, 3]))
    }

    func fremdesBild(adresse: String) async throws -> Anhanginhalt {
        try ruf("fremdesBild")
        return Anhanginhalt(dateiname: "x", medientyp: "text/html", inhalt: Data())
    }

    // MARK: Images, attachments, signature kind (#11776)

    /// Sender → approved, like the core's `bilderfreigaben`.
    var imageApprovals: Set<String> = []
    /// Message → what `bilderstand` reports for it; missing ones: no approval.
    var imageStates: [String: Bilderstand] = [:]
    /// What `entwurfAnhaengen` received, call by call.
    private(set) var attached: [[Datei]] = []
    var draftAttachments: [AnhangAnsicht] = []

    func anhang(anhangId: String) async throws -> Anhanginhalt {
        try ruf("anhang:\(anhangId)")
        return Anhanginhalt(dateiname: "rechnung.pdf", medientyp: "application/pdf", inhalt: Data("%PDF".utf8))
    }

    func bilderstand(nachrichtIds: [String]) async throws -> [Bilderstand] {
        try ruf("bilderstand")
        return nachrichtIds.map { id in
            imageStates[id] ?? Bilderstand(nachrichtId: id, absender: "", freigabe: .keine)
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

    func entwurfAnhaengen(entwurfId: String, dateien: [Datei]) async throws -> [AnhangAnsicht] {
        try ruf("entwurfAnhaengen")
        attached.append(dateien)
        draftAttachments += dateien.enumerated().map { offset, datei in
            AnhangAnsicht(
                id: "\(entwurfId)/\(draftAttachments.count + offset)", dateiname: datei.dateiname,
                medientyp: datei.medientyp ?? "application/octet-stream", groesse: UInt64(datei.inhalt.count),
                inline: false, contentId: nil
            )
        }
        return draftAttachments
    }

    func entwurfAnhangEntfernen(entwurfId: String, anhangId: String) async throws -> [AnhangAnsicht] {
        try ruf("entwurfAnhangEntfernen:\(anhangId)")
        draftAttachments.removeAll { $0.id == anhangId }
        return draftAttachments
    }

    func signaturArtSetzen(kontoId: String, art: Signaturart) async throws -> Signatur {
        try ruf("signaturArtSetzen:\(art)")
        let stand = try await signatur(kontoId: kontoId)
        let neu = Signatur(
            art: art, text: stand.text, html: stand.html, bilder: stand.bilder, textfassung: stand.textfassung,
            fremdeBilder: stand.fremdeBilder, hinweise: []
        )
        signaturStand = neu
        return neu
    }

    /// Wie der Kern: Was umzieht, fehlt danach im Ordner.
    private func umziehen(_ ordnerId: String, _ threadIds: [String]) -> Verschiebung {
        zeilenJeOrdner[ordnerId]?.removeAll { threadIds.contains($0.threadId) }
        return verschiebung
    }

    func gespraecheWegraeumen(ordnerId: String, threadIds: [String], ziel: Ordnerrolle) async throws -> Verschiebung {
        try ruf("wegraeumen:\(ziel)")
        return umziehen(ordnerId, threadIds)
    }

    func gespraecheVerschieben(ordnerId: String, threadIds: [String], nachOrdnerId: String) async throws -> Verschiebung {
        try ruf("verschieben:\(nachOrdnerId)")
        return umziehen(ordnerId, threadIds)
    }

    func schlummern(ordnerId: String, threadIds: [String], bis: Int64) async throws -> Verschiebung {
        try ruf("schlummern")
        return umziehen(ordnerId, threadIds)
    }

    func verschiebenRueckgaengig(verschiebung: Verschiebung) async throws {
        try ruf("rueckgaengig")
    }

    func schreibvorlage(kontoId: String, art: Schreibart, bezugNachrichtId: String?) async throws -> Schreibvorlage {
        try ruf("schreibvorlage")
        guard let vorlage else { throw Fehler.NichtGefunden(was: "Vorlage") }
        return vorlage
    }

    func entwuerfe(ordnerId: String) async throws -> [ThreadZeile] {
        try ruf("entwuerfe")
        return zeilenJeOrdner[ordnerId] ?? []
    }

    func entwuerfeAbgleichen(kontoId: String) async throws {
        try ruf("entwuerfeAbgleichen")
    }

    func entwurfOeffnen(ordnerId: String, schluessel: String) async throws -> Entwurf {
        try ruf("entwurfOeffnen")
        guard let entwurf else { throw Fehler.NichtGefunden(was: schluessel) }
        return entwurf
    }

    func entwurfSpeichern(entwurfId: String, stand: Int64, inhalt: Entwurfsinhalt) async throws -> [AnhangAnsicht] {
        try ruf("entwurfSpeichern")
        gespeichert.append((stand, inhalt))
        return draftAttachments
    }

    func entwurfBilderAblegen(entwurfId: String, bilder: [Bild]) async throws {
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

    func suchen(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> Suchergebnis {
        try ruf("suchen")
        return suche(abfrage)
    }

    func suchenAufServer(kontoId: String, abfrage: String, anzahl: UInt32) async throws -> Suchergebnis {
        try ruf("suchenAufServer")
        return serversuche(abfrage)
    }

    func sucheNachtragen(anzahl: UInt32) async throws -> UInt32 {
        try ruf("sucheNachtragen")
        return 0
    }

    // MARK: The assistant (#11776)

    var assistantSource: Assistentquelle = .aus
    var assistantKey = false
    var consents: [String: Int64] = [:]
    var ollamaModels: [String] = []
    /// What summarizing answers, or how it fails.
    var summary = "Kurz gesagt."
    var summaryFailure: Assistentfehler?
    var situation = Assistentlage(zusammenfassung: nil, antwort: nil, ordner: nil)

    func assistentEinstellung() async throws -> Assistentquelle {
        try ruf("assistentEinstellung")
        return assistantSource
    }

    /// Like the core: another target revokes every consent.
    func assistentEinstellen(quelle: Assistentquelle) async throws -> Assistentquelle {
        try ruf("assistentEinstellen")
        if target(assistantSource) != target(quelle) { consents = [:] }
        assistantSource = quelle
        return quelle
    }

    private func target(_ quelle: Assistentquelle) -> String? {
        switch quelle {
        case .aus: nil
        case .anthropic: "anthropic"
        case .claudeAbo: "claude_abo"
        case let .ollama(adresse, _): "ollama \(adresse)"
        }
    }

    func assistentOllamaPruefen(adresse: String) async throws -> Ollamaangabe {
        try ruf("assistentOllamaPruefen")
        return Ollamaangabe(adresse: adresse.trimmingCharacters(in: .whitespaces), hinweis: nil)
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

    func assistentLage(ordnerId: String, threadId: String) async throws -> Assistentlage {
        try ruf("assistentLage")
        return situation
    }

    func assistentLageVergessen(ordnerId: String, threadId: String) async throws {
        try ruf("assistentLageVergessen")
        situation = Assistentlage(zusammenfassung: nil, antwort: nil, ordner: nil)
    }
}

/// Eine Frage nach der Mailliste.
struct Listenfrage: Equatable {
    var filter = Listenfilter.alle
    var sortierung = Sortierung.neuesteZuerst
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

func zeile(_ id: String, betreff: String = "Betreff", am: Int64 = 1_000, ungelesen: Bool = false, markiert: Bool = false, anhang: Bool = false) -> ThreadZeile {
    ThreadZeile(
        threadId: id, betreff: betreff, beteiligte: ["Anna"], vorschau: "", letzteNachrichtAm: am,
        anzahl: 1, ungelesen: ungelesen, markiert: markiert, hatAnhang: anhang, schlummertBis: nil
    )
}

func ordner(_ id: String, _ rolle: Ordnerrolle, _ name: String) -> OrdnerAnsicht {
    OrdnerAnsicht(id: id, pfad: name, beschriftung: name, rolle: rolle, gesamt: 0, ungelesen: 0)
}

func konto(_ id: String, gesundheit: Gesundheit = .gut) -> KontoAnsicht {
    KontoAnsicht(id: id, beschriftung: "\(id)@example.org", adresse: "\(id)@example.org", absendername: nil, gesundheit: gesundheit, ungelesen: 0)
}

func nachricht(_ id: String, ungelesen: Bool = false, koerper: Koerper = .text(inhalt: "Hallo")) -> NachrichtAnsicht {
    NachrichtAnsicht(
        id: id, threadId: "t", betreff: "Betreff", von: Adresse(name: "Anna", adresse: "anna@example.org"),
        an: [], kopie: [], blindkopie: [], gesendetAm: 0, ungelesen: ungelesen, koerper: koerper, anhaenge: []
    )
}

func inhalt(art: Schreibart = .neu, an: String = "", betreff: String = "", text: String = "") -> Entwurfsinhalt {
    Entwurfsinhalt(kontoId: "k", art: art, bezugNachrichtId: nil, an: an, kopie: "", blindkopie: "", betreff: betreff, text: text, mitSignatur: false, dokument: nil)
}

/// Lässt den Hauptakteur laufen, bis geplante Aufgaben dran waren.
@MainActor
func bisRuhig(_ runden: Int = 20) async {
    for _ in 0..<runden {
        await Task.yield()
        try? await Task.sleep(for: .milliseconds(5))
    }
}
