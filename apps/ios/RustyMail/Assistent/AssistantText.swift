import Foundation
@preconcurrency import RustyMailKern

// What the assistant's screens say, worded as on the desktop
// (`assistent_seite.rs`, `assistent.rs`). Only words: what is stored, what
// goes out and when is decided by the core, and its error sentences come
// from the core too.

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

/// The core's sentence for an assistant error (`assistant_error_text`):
/// UniFFI's Swift errors carry only the fields, so the app asks the core
/// instead of keeping its own copy of the words.
func assistantMessage(_ error: Assistentfehler) -> String {
    assistantErrorText(error: error)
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
