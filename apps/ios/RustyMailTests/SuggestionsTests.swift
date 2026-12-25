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
        suggestions.suggestReply(place, answered: "n1")
    }

    private func nothingSentOrMoved() async {
        let calls = await attrappe.aufrufe
        #expect(calls.filter { $0.hasPrefix("entwurfSenden") || $0.hasPrefix("umziehen") || $0.hasPrefix("schlummern") || $0.hasPrefix("verschieben") }.isEmpty)
    }

    private func round(_ suggestions: Suggestions) -> ReplyRound? {
        guard case let .reply(round)? = suggestions.shown[place]?.reply else { return nil }
        return round
    }

    private func reply(_ text: String) -> SuggestedReply {
        SuggestedReply(text: text, origin: "von Ollama qwen3:8b", answered: "n1")
    }

    /// As on the desktop: the card shows it, and only the tap opens it.
    @Test func aReplyWaitsInTheCardUntilItIsOpened() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.holdAnswer = true }
        let task = ask(suggestions)
        await bisRuhig()
        #expect(suggestions.shown[place]?.reply == .running(
            "Ollama qwen3:8b schreibt einen Antwortvorschlag … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern."
        ))
        await attrappe.answer()
        await task.value
        #expect(round(suggestions) == ReplyRound(reply: reply("Gern am [Datum].")))
        suggestions.openReply(place) { [opened] in opened.replies.append($0) }
        #expect(opened.replies == [reply("Gern am [Datum].")])
        #expect(suggestions.shown.isEmpty)
        await nothingSentOrMoved()
    }

    /// Every round sends the text so far and all instructions, the new one last.
    @Test func aRevisionBuildsOnTheOnesBefore() async {
        let suggestions = await suggestions()
        await ask(suggestions).value
        #expect(suggestions.reviseReply(place, "  ") == nil, "nothing said, nothing asked")
        await attrappe.aendern { $0.revisedReply = "Montag, Dienstag?" }
        await suggestions.reviseReply(place, " fünf Termine ")?.value
        await attrappe.aendern { $0.revisedReply = "Montag?" }
        await suggestions.reviseReply(place, "kürzer")?.value
        #expect(await attrappe.revisions == [
            ["n1", "Gern am [Datum].", "fünf Termine"],
            ["n1", "Montag, Dienstag?", "fünf Termine", "kürzer"],
        ])
        #expect(round(suggestions) == ReplyRound(reply: reply("Montag?"), instructions: ["fünf Termine", "kürzer"]))
        await nothingSentOrMoved()
    }

    @Test func whileRevisingTheOldTextStaysAndNothingOpens() async {
        let suggestions = await suggestions()
        await ask(suggestions).value
        await attrappe.aendern { $0.holdAnswer = true }
        let task = suggestions.reviseReply(place, "kürzer")
        await bisRuhig()
        #expect(round(suggestions)?.reply == reply("Gern am [Datum]."))
        #expect(round(suggestions)?.revising?.hasPrefix("Ollama qwen3:8b überarbeitet den Vorschlag …") == true)
        #expect(suggestions.reviseReply(place, "länger") == nil, "one at a time")
        suggestions.openReply(place) { [opened] in opened.replies.append($0) }
        #expect(opened.replies.isEmpty)
        suggestions.closeReply(place)
        await attrappe.answer()
        await task?.value
        #expect(suggestions.shown.isEmpty, "closed stays closed")
    }

    @Test func aFailedRevisionKeepsTheReplyAndSaysWhy() async {
        let suggestions = await suggestions()
        await ask(suggestions).value
        await attrappe.aendern { $0.assistantFailure = .TooLong(chars: 70000, limit: 60000) }
        await suggestions.reviseReply(place, "kürzer")?.value
        #expect(round(suggestions)?.reply == reply("Gern am [Datum]."))
        #expect(round(suggestions)?.instructions == [])
        #expect(round(suggestions)?.revising == nil)
        guard case let .failed(text, settings)? = round(suggestions)?.problem else {
            Issue.record("No reason shown")
            return
        }
        #expect(text.hasPrefix("Gespräch, Entwurf und Anweisungen sind zusammen zu lang"))
        #expect(!settings)
    }

    /// The core is asked for exactly the open message; an earlier one keeps its reply.
    @Test func theReplyAnswersTheMessageAskedFor() async {
        let suggestions = await suggestions()
        await ask(suggestions).value
        await suggestions.suggestReply(place, answered: "n2").value
        #expect(round(suggestions)?.reply.answered == "n2")
        let calls = await attrappe.aufrufe
        #expect(calls.filter { $0.hasPrefix("assistentAntwortVorschlagen") } == ["assistentAntwortVorschlagen n1", "assistentAntwortVorschlagen n2"])
    }

    @Test func closedWhileRunningStaysClosed() async {
        let suggestions = await suggestions()
        await attrappe.aendern { $0.holdAnswer = true }
        let task = ask(suggestions)
        await bisRuhig()
        suggestions.closeReply(place)
        await attrappe.answer()
        await task.value
        #expect(suggestions.shown.isEmpty)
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
