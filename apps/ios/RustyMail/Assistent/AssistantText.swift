import Foundation
@preconcurrency import RustyMailKern

// What the assistant's screens say, worded as on the desktop
// (`assistent_seite.rs`, `assistent.rs`). Only words: what is stored, what
// goes out and when is decided by the core.

/// Where Ollama usually listens. On an iPhone it is another machine.
let ollamaDefaultAddress = "http://127.0.0.1:11434"

/// Anthropic's models to choose from; the first is the default.
let claudeModels: [(id: String, name: String)] = [
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-haiku-5-5", "Haiku 5.5"),
]

/// The known models, and a differently stored one by its name, so it is not
/// chosen invisibly.
func claudeModelChoices(stored: String?) -> [(id: String, name: String)] {
    guard let stored, !claudeModels.contains(where: { $0.id == stored }) else { return claudeModels }
    return claudeModels + [(stored, stored)]
}

/// The row of sources. Unlike `Assistentquelle` without details: Ollama can
/// be chosen before a model is known. Claude by subscription runs a program
/// on a computer and is not offered on the iPhone.
enum SourceChoice: CaseIterable, Hashable {
    case off, claude, ollama

    init(_ source: Assistentquelle) {
        switch source {
        case .aus, .claudeAbo: self = .off
        case .anthropic: self = .claude
        case .ollama: self = .ollama
        }
    }

    var name: String {
        switch self {
        case .off: "Aus"
        case .claude: "Claude"
        case .ollama: "Ollama"
        }
    }
}

/// Is the address this device? Only what is certain without a lookup.
func onThisDevice(_ address: String) -> Bool {
    guard let host = URL(string: address.trimmingCharacters(in: .whitespaces))?.host(percentEncoded: false)?.lowercased() else {
        return false
    }
    return host == "localhost" || host == "::1" || host.hasPrefix("127.")
}

/// The sentence at the consent: where the text of the mails goes. Factual,
/// with no promise about what happens there.
func targetSentence(_ source: Assistentquelle) -> String? {
    let start = "Der Text der Mails, die du zusammenfassen lässt,"
    switch source {
    case .aus:
        return nil
    case .anthropic:
        return "\(start) geht an Anthropic (USA)."
    case .claudeAbo:
        return "\(start) geht über dein installiertes claude an Anthropic (USA), abgerechnet über dein Abo."
    case let .ollama(adresse, _) where onThisDevice(adresse):
        return "\(start) bleibt auf diesem Gerät (Ollama unter \(adresse))."
    case let .ollama(adresse, _):
        return "\(start) geht an das Ollama unter \(adresse)."
    }
}

/// Who wrote a suggestion, for the mark above a summary.
func origin(_ source: Assistentquelle) -> String? {
    switch source {
    case .aus: nil
    case .anthropic: "von Claude"
    case .claudeAbo: "von Claude (Abo)"
    case let .ollama(_, modell): "von Ollama \(modell)"
    }
}

/// What stands under the page after a source was saved.
func savedSentence(_ source: Assistentquelle, consentsReset: Bool) -> String {
    var sentence = targetSentence(source).map { "Gespeichert. \($0)" } ?? "Der Assistent ist aus."
    if consentsReset {
        sentence += " Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein."
    }
    return sentence
}

let switchSentence = "Wechselst du zu einem anderen Ziel, musst du den Assistenten für jedes Konto neu einschalten."

/// The line while summarizing. Honest about Ollama: a model that is not
/// loaded yet is loaded first, and RustyMail does not ask whether it is.
func runningSentence(origin: String, ollama: Bool) -> String {
    let who = origin.hasPrefix("von ") ? String(origin.dropFirst(4)) : origin
    return ollama
        ? "\(who) fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern."
        : "\(who) fasst zusammen …"
}

/// The core's error as a sentence, in the core's words (they contain neither
/// key nor mail), plus what a person can do.
func assistantMessage(_ error: Assistentfehler) -> String {
    switch error {
    case .Aus: "Der Assistent ist ausgeschaltet."
    case .KeineEinwilligung: "Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt."
    case .Laeuft: "Für dieses Gespräch läuft der Auftrag schon."
    case .KeinOrdner: "Es gibt keinen anderen Ordner, in den das Gespräch gehören könnte."
    case let .Mail(grund): "Das Gespräch ist nicht lesbar: \(grund)"
    case let .Speicher(grund): "Der lokale Speicher dieser App ist nicht lesbar: \(grund)"
    case let .Tresor(grund): "Der Schlüsselbund ist nicht erreichbar: \(grund)"
    case .KeinSchluessel: "Für Claude ist noch kein API-Schlüssel hinterlegt."
    case .SchluesselAbgelehnt: "Anthropic hat den API-Schlüssel abgelehnt. Bitte in den Einstellungen prüfen oder neu eintragen."
    case .KeinGuthaben: "Das Anthropic-Konto hat kein Guthaben mehr, oder seine Ausgabengrenze ist erreicht."
    case let .ZuVieleAnfragen(erneutInS):
        erneutInS.map { "Zu viele Anfragen an das Modell. Bitte in etwa \($0) Sekunden noch einmal." }
            ?? "Zu viele Anfragen an das Modell. Bitte etwas später noch einmal."
    case let .ModellNichtGefunden(modell): "Das Modell „\(modell)“ gibt es bei Anthropic nicht (oder nicht für dieses Konto)."
    case .Abgelehnt: "Das Modell hat abgelehnt."
    case .Abgebrochen: "Das Modell hat seine Antwort nicht zu Ende geschrieben."
    case let .Unbrauchbar(grund): "Die Antwort des Modells ist unbrauchbar: \(grund)"
    case let .ZuLang(zeichen, grenze): "Das Gespräch ist zu lang für den Assistenten (\(zeichen) Zeichen, höchstens \(grenze))."
    case let .OllamaNichtErreichbar(adresse): "Ollama läuft nicht unter \(adresse)."
    case let .ModellNichtGeladen(modell): "Modell \(modell) ist nicht geladen."
    case let .AdresseUngueltig(adresse): "„\(adresse)“ ist keine Adresse für Ollama (etwa http://192.168.1.20:11434)."
    case let .Netz(grund): "Keine Verbindung zum Modell: \(grund)"
    case let .Zeitueberschreitung(sekunden): "Das Modell hat nicht innerhalb von \(sekunden) Sekunden geantwortet."
    case let .Dienst(status): "Der Dienst hat mit Fehler \(status) geantwortet."
    case let .ProgrammNichtGefunden(programm): "\(programm) nicht gefunden."
    case let .NichtAngemeldet(programm): "\(programm) ist nicht angemeldet."
    case .AboGrenze: "Abo-Grenze erreicht. Bitte später noch einmal."
    case let .ProgrammFehler(programm): "\(programm) ist mit einem Fehler beendet."
    case let .Einrichtung(grund): "Der Assistent ist nicht einrichtbar: \(grund)"
    }
}

/// Whether the settings can fix it: then the card offers the way there.
func settingsHelp(_ error: Assistentfehler) -> Bool {
    switch error {
    case .Aus, .KeineEinwilligung, .KeinSchluessel, .SchluesselAbgelehnt, .ModellNichtGefunden,
         .OllamaNichtErreichbar, .ModellNichtGeladen, .AdresseUngueltig:
        true
    default:
        false
    }
}
