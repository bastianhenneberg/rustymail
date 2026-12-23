import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// The assistant on the iPhone (#11776): source, key, consent, summary.
@MainActor
@Suite("Assistant")
struct AssistantTests {
    let attrappe = Attrappe()

    private func settings() async -> AssistantSettingsModel {
        await attrappe.aendern { $0.kontenListe = [konto("k")] }
        let model = AssistantSettingsModel(quelle: FesteQuelle(attrappe: attrappe))
        await model.load()
        return model
    }

    @Test func choosingClaudeStoresItAtOnceAndSaysWhereMailsGo() async {
        let model = await settings()
        #expect(model.choice == .off)
        await model.choose(.claude)
        #expect(await attrappe.assistantSource == .anthropic(modell: "claude-sonnet-5-5"))
        #expect(model.feedback == .good("Gespeichert. Der Text der Mails, die du zusammenfassen lässt, geht an Anthropic (USA)."))
    }

    /// Another target revokes every consent; the page says so.
    @Test func anotherTargetTurnsTheAccountsOff() async {
        let model = await settings()
        await model.choose(.claude)
        await model.setConsent("k", true)
        #expect(model.consents["k"] != nil)
        model.ollamaAddress = "http://192.168.1.20:11434"
        await attrappe.aendern { $0.ollamaModels = ["llama3.1:8b"] }
        await model.choose(.ollama)
        #expect(await attrappe.assistantSource == .anthropic(modell: "claude-sonnet-5-5"), "Ollama waits for a model")
        await model.fetchModels()
        #expect(model.ollamaModel == "llama3.1:8b")
        #expect(model.canSaveOllama)
        await model.saveOllama()
        #expect(model.consents.isEmpty)
        #expect(model.feedback == .good(
            "Gespeichert. Der Text der Mails, die du zusammenfassen lässt, geht an das Ollama unter http://192.168.1.20:11434. "
                + "Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein."
        ))
    }

    /// The key goes to the core and the field is emptied; the page only knows whether there is one.
    @Test func theKeyLeavesTheField() async {
        let model = await settings()
        model.keyField = "sk-ant-test"
        await model.saveKey()
        #expect(model.keyField.isEmpty)
        #expect(model.keyStored)
        await model.removeKey()
        #expect(!model.keyStored)
    }

    @Test func targetSentenceNamesWhereTheTextGoes() {
        #expect(targetSentence(.aus) == nil)
        #expect(targetSentence(.ollama(adresse: "http://127.0.0.1:11434", modell: "m"))?.contains("bleibt auf diesem Gerät") == true)
        #expect(targetSentence(.ollama(adresse: "http://100.97.56.232:11434", modell: "m"))?.contains("geht an das Ollama unter") == true)
    }

    // MARK: Summary

    private func summary() -> SummaryModel {
        SummaryModel(quelle: FesteQuelle(attrappe: attrappe), ordnerId: "k/INBOX", threadId: "t")
    }

    @Test func withoutSourceThereIsNoButton() async {
        let model = summary()
        await model.load()
        #expect(!model.available)
    }

    @Test func aSummaryIsMarkedWithItsSource() async {
        await attrappe.aendern { $0.assistantSource = .anthropic(modell: "claude-sonnet-5-5") }
        let model = summary()
        await model.load()
        #expect(model.state == .idle)
        await model.summarize()
        #expect(model.state == .done(text: "Kurz gesagt.", origin: "von Claude"))
        await model.close()
        #expect(model.state == .idle)
        #expect(await attrappe.aufrufe.contains("assistentLageVergessen"))
    }

    @Test func withoutConsentAHintNotAnError() async {
        await attrappe.aendern {
            $0.assistantSource = .anthropic(modell: "claude-sonnet-5-5")
            $0.summaryFailure = .KeineEinwilligung(kontoId: "k")
        }
        let model = summary()
        await model.load()
        await model.summarize()
        // The core's sentence (`assistant_error_text`), then what was not done.
        #expect(model.state == .hint("Für dieses Konto ist der Assistent nicht freigegeben. Es wurde nichts verschickt."))
    }

    @Test func aRejectedKeyPointsToTheSettings() async {
        await attrappe.aendern {
            $0.assistantSource = .anthropic(modell: "claude-sonnet-5-5")
            $0.summaryFailure = .SchluesselAbgelehnt
        }
        let model = summary()
        await model.load()
        await model.summarize()
        guard case let .failed(_, settings) = model.state else {
            Issue.record("\(model.state)")
            return
        }
        #expect(settings)
    }

    /// Reopened, the conversation shows what the core still holds.
    @Test func reopeningShowsTheKeptSummary() async {
        await attrappe.aendern {
            $0.assistantSource = .ollama(adresse: "http://192.168.1.20:11434", modell: "llama3.1:8b")
            $0.situation = Assistentlage(zusammenfassung: .zusammenfassung(text: "Schon da."), antwort: nil, ordner: nil)
        }
        let model = summary()
        await model.load()
        #expect(model.state == .done(text: "Schon da.", origin: "von Ollama llama3.1:8b"))
    }

    /// Stars around a word make it bold instead of standing there; the line
    /// breaks of a list stay.
    @Test func summaryReadsWithoutMarkdownStars() {
        let shown = summaryText("1. **Mauer**: entfällt.\n2. Beginn im Februar.")
        #expect(String(shown.characters) == "1. Mauer: entfällt.\n2. Beginn im Februar.")
        let bold = shown.runs.contains { $0.inlinePresentationIntent?.contains(.stronglyEmphasized) == true }
        #expect(bold)
        #expect(String(summaryText("ohne Zeichen").characters) == "ohne Zeichen")
    }
}
