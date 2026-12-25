import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// The assistant on the iPhone (#11776): source, key, consent, summary.
@MainActor
@Suite("Assistant")
struct AssistantTests {
    let attrappe = Attrappe()
    /// The end of every sentence that says where the text goes.
    private let whatGoesOut = "was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext."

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
        #expect(await attrappe.assistantSource == .anthropic(model: "claude-sonnet-5-5"))
        #expect(model.feedback == .good("Gespeichert. An Anthropic (USA) geht nur, \(whatGoesOut)"))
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
        #expect(await attrappe.assistantSource == .anthropic(model: "claude-sonnet-5-5"), "Ollama waits for a model")
        await model.fetchModels()
        #expect(model.ollamaModel == "llama3.1:8b")
        #expect(model.canSaveOllama)
        await model.saveOllama()
        #expect(model.consents.isEmpty)
        #expect(model.feedback == .good(
            "Gespeichert. An das Ollama unter http://192.168.1.20:11434 geht nur, \(whatGoesOut) "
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
        #expect(targetSentence(.off) == nil)
        #expect(targetSentence(.ollama(address: "http://127.0.0.1:11434", model: "m"))?.hasPrefix("Alles bleibt auf diesem Gerät (Ollama unter http://127.0.0.1:11434).") == true)
        #expect(targetSentence(.ollama(address: "http://100.97.56.232:11434", model: "m"))?.hasPrefix("An das Ollama unter http://100.97.56.232:11434 geht nur, ") == true)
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
        await attrappe.aendern { $0.assistantSource = .anthropic(model: "claude-sonnet-5-5") }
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
            $0.assistantSource = .anthropic(model: "claude-sonnet-5-5")
            $0.summaryFailure = .NoConsent(accountId: "k")
        }
        let model = summary()
        await model.load()
        await model.summarize()
        #expect(model.state == .trouble(.hint("Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt.")))
    }

    @Test func aRejectedKeyPointsToTheSettings() async {
        await attrappe.aendern {
            $0.assistantSource = .anthropic(model: "claude-sonnet-5-5")
            $0.summaryFailure = .KeyRejected
        }
        let model = summary()
        await model.load()
        await model.summarize()
        guard case let .trouble(.failed(_, settings)) = model.state else {
            Issue.record("\(model.state)")
            return
        }
        #expect(settings)
    }

    /// Reopened, the conversation shows what the core still holds.
    @Test func reopeningShowsTheKeptSummary() async {
        await attrappe.aendern {
            $0.assistantSource = .ollama(address: "http://192.168.1.20:11434", model: "llama3.1:8b")
            $0.situation = AssistantState(summary: .summary(text: "Schon da."), response: nil, folder: nil)
        }
        let model = summary()
        await model.load()
        #expect(model.state == .done(text: "Schon da.", origin: "von Ollama llama3.1:8b"))
    }
}
