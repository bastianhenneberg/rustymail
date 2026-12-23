import SwiftUI
@preconcurrency import RustyMailKern

/// Settings → Assistent, as on the desktop: the source, then the accounts it
/// may read. With each source stands where the text of the mails goes —
/// only that, no claims about what happens there.
struct AssistantSettingsScreen: View {
    @State private var model: AssistantSettingsModel
    @Environment(\.farben) private var farben

    init(umgebung: Umgebung) {
        _model = State(initialValue: AssistantSettingsModel(quelle: umgebung.quelle))
    }

    var body: some View {
        Form {
            Section {
                Picker(T.source, selection: Binding(get: { model.choice }, set: { new in Task { await model.choose(new) } })) {
                    ForEach(SourceChoice.allCases, id: \.self) { choice in
                        Text(choice.name).tag(choice)
                    }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("assistentQuelle")
            } header: {
                Text(T.source)
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(T.assistantPageHint)
                    Text(T.sourceExplained)
                    if !model.consents.isEmpty { Text(switchSentence) }
                }
            }
            switch model.choice {
            case .off: EmptyView()
            case .claude: claude
            case .ollama: ollama
            }
            accounts
            if let feedback = model.feedback {
                Section {
                    switch feedback {
                    case let .good(text):
                        Text(text).foregroundStyle(farben.text)
                    case let .failure(text):
                        Text(text).foregroundStyle(farben.fehler)
                    }
                }
                .accessibilityIdentifier("assistentRueckmeldung")
            }
        }
        .schemazeile(farben.formzeile)
        .schemagrund(farben.formgrund)
        .disabled(model.busy)
        .overlay { if !model.loaded || model.busy { ProgressView() } }
        .navigationTitle(T.assistant)
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.load() }
    }

    private var claude: some View {
        Section {
            Picker(T.model, selection: Binding(get: { model.claudeModel }, set: { id in Task { await model.chooseClaudeModel(id) } })) {
                ForEach(claudeModelChoices(stored: model.claudeModel), id: \.id) { choice in
                    Text(choice.name).tag(choice.id)
                }
            }
            .accessibilityIdentifier("claudeModell")
            if model.keyStored && !model.changingKey {
                LabeledContent(T.apiKey, value: T.saved)
                Button(T.change) { model.changingKey = true }
                Button(T.remove, role: .destructive) { Task { await model.removeKey() } }
                    .accessibilityIdentifier("schluesselEntfernen")
            } else {
                SecureField(model.keyStored ? T.newApiKey : T.apiKeyPlaceholder, text: $model.keyField)
                    .textContentType(.password)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .accessibilityIdentifier("schluessel")
                Button(T.save) { Task { await model.saveKey() } }
                    .disabled(model.keyField.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("schluesselSpeichern")
                if model.changingKey {
                    Button(T.cancel) {
                        model.keyField = ""
                        model.changingKey = false
                    }
                }
            }
        } header: {
            Text("Claude") // i18n: keep — product name
        } footer: {
            Text(T.keyInKeychain)
        }
    }

    private var ollama: some View {
        Section {
            TextField(T.address, text: $model.ollamaAddress)
                .keyboardType(.URL)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onSubmit { Task { await model.fetchModels() } }
                .accessibilityIdentifier("ollamaAdresse")
            Button(T.fetchModels) { Task { await model.fetchModels() } }
                .accessibilityIdentifier("modelleAbrufen")
            if let models = model.ollamaModels, !models.isEmpty {
                Picker(T.model, selection: $model.ollamaModel) {
                    ForEach(models, id: \.self) { Text($0).tag($0) }
                }
                .accessibilityIdentifier("ollamaModell")
            }
            Button(T.save) { Task { await model.saveOllama() } }
                .disabled(!model.canSaveOllama)
                .accessibilityIdentifier("ollamaSpeichern")
        } header: {
            Text("Ollama") // i18n: keep — product name
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                if let hint = model.addressHint { Text(hint) }
                Text(T.noOllamaOnIphone)
            }
        }
    }

    private var accounts: some View {
        Section {
            if model.accounts.isEmpty {
                Text(T.noAccountYet).foregroundStyle(.secondary)
            }
            ForEach(model.accounts, id: \.id) { account in
                let since = model.consents[account.id]
                VStack(alignment: .leading, spacing: 4) {
                    Toggle(isOn: Binding(get: { since != nil }, set: { on in Task { await model.setConsent(account.id, on) } })) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(account.label)
                            Text(account.address).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                    .disabled(model.source == .off && since == nil)
                    .accessibilityIdentifier("einwilligung")
                    if let since, let target = targetSentence(model.source) {
                        Text(T.consentSince(target, Date(millisekunden: since).formatted(.dateTime.day().month(.wide).year().hour().minute().locale(appLocale))))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    }
                }
            }
        } header: {
            Text(T.accounts)
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text(T.assistantAccountsHint)
                if model.source == .off { Text(T.pickSourceFirst) }
            }
        }
    }
}
