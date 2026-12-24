import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Suggested replies and folders: when they open, when they wait, and that
/// neither sends or moves.
@MainActor
@Suite("Assistant: suggestions")
struct SuggestionsTests {
    let attrappe = Attrappe()
    private let place = ConversationPlace(folderId: "k/INBOX", threadId: "t")
    private let opened = Opened()

    private final class Opened {
        var replies: [SuggestedReply] = []
    }

    private func suggestions(_ source: AssistantSource = .ollama(address: "http://100.97.10.160:11434", model: "qwen3:8b")) async -> Suggestions {
        await attrappe.aendern { $0.assistantSource = source }
        return Suggestions(quelle: FesteQuelle(attrappe: attrappe))
    }

    private func ask(_ suggestions: Suggestions) -> Task<Void, Never> {
        suggestions.suggestReply(place, answered: "n1") { [opened] in opened.replies.append($0) }
    }

    private func nothingSentOrMoved() async {
        let calls = await attrappe.aufrufe
        #expect(calls.filter { $0.hasPrefix("entwurfSenden") || $0.hasPrefix("umziehen") || $0.hasPrefix("schlummern") || $0.hasPrefix("verschieben") }.isEmpty)
    }

    @Test func aReplyOpensWhenThePersonIsStillThere() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.holdAnswer = true }
        suggestions.enter(place)
        let task = ask(suggestions)
        await bisRuhig()
        #expect(suggestions.shown[place]?.reply == .running(
            "Ollama qwen3:8b schreibt einen Antwortvorschlag … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern."
        ))
        await attrappe.answer()
        await task.value
        #expect(opened.replies == [SuggestedReply(text: "Gern am [Datum].", origin: "von Ollama qwen3:8b", answered: "n1")])
        #expect(suggestions.shown.isEmpty)
        await nothingSentOrMoved()
    }

    /// Whoever has gone elsewhere is not interrupted: the card waits.
    @Test func elsewhereTheCardWaits() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.holdAnswer = true }
        suggestions.enter(place)
        let task = ask(suggestions)
        await bisRuhig()
        suggestions.leave(place)
        await attrappe.answer()
        await task.value
        #expect(opened.replies.isEmpty)
        let reply = SuggestedReply(text: "Gern am [Datum].", origin: "von Ollama qwen3:8b", answered: "n1")
        #expect(suggestions.shown[place]?.reply == .reply(reply))
        suggestions.openReply(place) { [opened] in opened.replies.append($0) }
        #expect(opened.replies == [reply])
    }

    /// The core is asked for exactly the open message; an earlier one keeps its reply.
    @Test func theReplyAnswersTheMessageAskedFor() async {
        let suggestions = await suggestions()
        suggestions.enter(place)
        await ask(suggestions).value
        await suggestions.suggestReply(place, answered: "n2") { [opened] in opened.replies.append($0) }.value
        #expect(opened.replies.map(\.answered) == ["n1", "n2"])
        let calls = await attrappe.aufrufe
        #expect(calls.filter { $0.hasPrefix("assistentAntwortVorschlagen") } == ["assistentAntwortVorschlagen n1", "assistentAntwortVorschlagen n2"])
    }

    @Test func closedWhileRunningStaysClosed() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.holdAnswer = true }
        suggestions.enter(place)
        let task = ask(suggestions)
        await bisRuhig()
        suggestions.closeReply(place)
        await attrappe.answer()
        await task.value
        #expect(suggestions.shown.isEmpty)
        #expect(opened.replies.isEmpty)
    }

    @Test func aFolderOrNoneIsOnlyShown() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.suggestedFolder = FolderSuggestion(folderId: "k/Kunden/Müller", name: "Kunden / Müller") }
        await suggestions.suggestFolder(place).value
        #expect(suggestions.shown[place]?.folder == .folder(id: "k/Kunden/Müller", name: "Kunden / Müller", origin: "von Ollama qwen3:8b"))
        await attrappe.aendern { $0.suggestedFolder = nil }
        await suggestions.suggestFolder(place).value
        #expect(suggestions.shown[place]?.folder == .noFolder(origin: "von Ollama qwen3:8b"))
        await nothingSentOrMoved()
        suggestions.closeFolder(place)
        #expect(suggestions.shown.isEmpty)
    }

    @Test func withoutConsentAHintAndWithoutASourceNothing() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.assistantFailure = .NoConsent(accountId: "k") }
        await suggestions.suggestFolder(place).value
        #expect(suggestions.shown[place]?.folder == .trouble(.hint(
            "Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt."
        )))
        await attrappe.aendern { $0.assistantSource = .off }
        await suggestions.suggestFolder(place).value
        #expect(suggestions.shown.isEmpty)
    }

    /// An own reply below does not matter as long as the other one is open (#11902).
    @Test func theOpenMessageIsAnsweredLikeReply() {
        var mine = nachricht("n2")
        mine.fromMe = true
        #expect(antwortziel([nachricht("n1"), mine], Stapel(offen: ["n1"]))?.id == "n1")
        #expect(antwortziel([nachricht("n1"), mine], Stapel(offen: ["n1", "n2"]))?.id == "n2")
        #expect(antwortziel([], Stapel()) == nil)
    }
}
