import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Settings → Assistent: where the assistant gets its suggestions, and which
/// accounts it may read. What is stored the core knows; here is only what the
/// page shows. The API key goes to the core's vault (the Keychain) and is gone
/// for the page afterwards: it only asks *whether* one is there.
@MainActor
@Observable
final class AssistantSettingsModel {
    enum Feedback: Equatable {
        case good(String)
        case failure(String)
    }

    private let quelle: any KernQuelle
    /// What the core has stored.
    private(set) var source: Assistentquelle = .aus
    /// What the row of sources shows. Differs only while Ollama is chosen but
    /// no model is stored yet.
    var choice: SourceChoice = .off
    private(set) var keyStored = false
    /// “Ändern” pressed: the field is back.
    var changingKey = false
    var keyField = ""
    var ollamaAddress = ollamaDefaultAddress
    /// The core's hint on the address (unencrypted on the network).
    private(set) var addressHint: String?
    /// The models of the Ollama at `modelsFor`; `nil`: not asked yet.
    private(set) var ollamaModels: [String]?
    private(set) var modelsFor = ""
    var ollamaModel = ""
    private(set) var accounts: [KontoAnsicht] = []
    /// Per account: since when consented (ms), absent if not.
    private(set) var consents: [String: Int64] = [:]
    private(set) var busy = false
    private(set) var loaded = false
    private(set) var feedback: Feedback?

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    var claudeModel: String {
        if case let .anthropic(modell) = source { return modell }
        return claudeModels[0].id
    }

    func load() async {
        do {
            let kern = try await quelle.kern()
            source = try await kern.assistentEinstellung()
            choice = SourceChoice(source)
            keyStored = try await kern.assistentSchluesselVorhanden()
            if case let .ollama(adresse, modell) = source {
                ollamaAddress = adresse
                ollamaModel = modell
            }
            accounts = try await kern.konten()
            try await loadConsents(kern)
        } catch {
            feedback = .failure(alsMeldung(error))
        }
        loaded = true
    }

    private func loadConsents(_ kern: any KernDienst) async throws {
        var found: [String: Int64] = [:]
        for account in accounts {
            found[account.id] = try await kern.assistentEinwilligung(kontoId: account.id)
        }
        consents = found
    }

    /// Off and Claude take effect at once; Ollama waits for a model.
    func choose(_ new: SourceChoice) async {
        choice = new
        switch new {
        case .off: await store(.aus)
        case .claude: await store(.anthropic(modell: claudeModel))
        case .ollama:
            if case .ollama = source { return }
            feedback = nil
        }
    }

    func chooseClaudeModel(_ id: String) async {
        await store(.anthropic(modell: id))
    }

    func saveOllama() async {
        await store(.ollama(adresse: ollamaAddress, modell: ollamaModel))
    }

    private func store(_ new: Assistentquelle) async {
        guard new != source else { return }
        let hadConsents = !consents.isEmpty
        await run {
            let kern = try await self.quelle.kern()
            self.source = try await kern.assistentEinstellen(quelle: new)
            self.choice = SourceChoice(self.source)
            if case let .ollama(adresse, _) = self.source { self.ollamaAddress = adresse }
            try await self.loadConsents(kern)
            self.feedback = .good(savedSentence(self.source, consentsReset: hadConsents && self.consents.isEmpty))
        }
    }

    func saveKey() async {
        let key = keyField
        keyField = ""
        await run {
            try await self.quelle.kern().assistentSchluesselSetzen(schluessel: key)
            self.keyStored = true
            self.changingKey = false
            self.feedback = .good("API-Schlüssel gespeichert.")
        }
    }

    func removeKey() async {
        await run {
            try await self.quelle.kern().assistentSchluesselLoeschen()
            self.keyStored = false
            self.changingKey = false
            self.feedback = .good("API-Schlüssel entfernt.")
        }
    }

    /// Checks the address as the core would store it, then asks that Ollama
    /// for its models. Loads nothing.
    func fetchModels() async {
        await run {
            let kern = try await self.quelle.kern()
            let checked = try await kern.assistentOllamaPruefen(adresse: self.ollamaAddress)
            self.ollamaAddress = checked.adresse
            self.addressHint = checked.hinweis
            let models = try await kern.assistentOllamaModelle(adresse: checked.adresse)
            self.ollamaModels = models
            self.modelsFor = checked.adresse
            if !models.contains(self.ollamaModel) { self.ollamaModel = models.first ?? "" }
            self.feedback = models.isEmpty ? .failure("Dieses Ollama kennt noch kein Modell.") : nil
        }
    }

    var canSaveOllama: Bool {
        !ollamaModel.isEmpty && ollamaModels != nil && modelsFor == ollamaAddress.trimmingCharacters(in: .whitespaces)
    }

    func setConsent(_ kontoId: String, _ on: Bool) async {
        await run {
            let since = try await self.quelle.kern().assistentEinwilligen(kontoId: kontoId, ja: on)
            self.consents[kontoId] = since
        }
    }

    private func run(_ work: @escaping @MainActor () async throws -> Void) async {
        busy = true
        defer { busy = false }
        do {
            try await work()
        } catch {
            feedback = .failure(alsMeldung(error))
        }
    }
}
