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
                Picker("Quelle", selection: Binding(get: { model.choice }, set: { new in Task { await model.choose(new) } })) {
                    ForEach(SourceChoice.allCases, id: \.self) { choice in
                        Text(choice.name).tag(choice)
                    }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("assistentQuelle")
            } header: {
                Text("Quelle")
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Welches Modell die Mails liest. Ohne Quelle ist RustyMail ein Mail-Client ohne Assistent.")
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
        .navigationTitle("Assistent")
        .navigationBarTitleDisplayMode(.inline)
        .task { await model.load() }
    }

    private var claude: some View {
        Section {
            Picker("Modell", selection: Binding(get: { model.claudeModel }, set: { id in Task { await model.chooseClaudeModel(id) } })) {
                ForEach(claudeModelChoices(stored: model.claudeModel), id: \.id) { choice in
                    Text(choice.name).tag(choice.id)
                }
            }
            .accessibilityIdentifier("claudeModell")
            if model.keyStored && !model.changingKey {
                LabeledContent("API-Schlüssel", value: "Gespeichert")
                Button("Ändern") { model.changingKey = true }
                Button("Entfernen", role: .destructive) { Task { await model.removeKey() } }
                    .accessibilityIdentifier("schluesselEntfernen")
            } else {
                SecureField(model.keyStored ? "Neuer API-Schlüssel" : "API-Schlüssel (sk-ant-…)", text: $model.keyField)
                    .textContentType(.password)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .accessibilityIdentifier("schluessel")
                Button("Speichern") { Task { await model.saveKey() } }
                    .disabled(model.keyField.trimmingCharacters(in: .whitespaces).isEmpty)
                    .accessibilityIdentifier("schluesselSpeichern")
                if model.changingKey {
                    Button("Abbrechen") {
                        model.keyField = ""
                        model.changingKey = false
                    }
                }
            }
        } header: {
            Text("Claude")
        } footer: {
            Text("Der Schlüssel liegt im Schlüsselbund dieses iPhones, nie in der Datenbank. Die App zeigt ihn nicht wieder an.")
        }
    }

    private var ollama: some View {
        Section {
            TextField("Adresse", text: $model.ollamaAddress)
                .keyboardType(.URL)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onSubmit { Task { await model.fetchModels() } }
                .accessibilityIdentifier("ollamaAdresse")
            Button("Modelle abrufen") { Task { await model.fetchModels() } }
                .accessibilityIdentifier("modelleAbrufen")
            if let models = model.ollamaModels, !models.isEmpty {
                Picker("Modell", selection: $model.ollamaModel) {
                    ForEach(models, id: \.self) { Text($0).tag($0) }
                }
                .accessibilityIdentifier("ollamaModell")
            }
            Button("Speichern") { Task { await model.saveOllama() } }
                .disabled(!model.canSaveOllama)
                .accessibilityIdentifier("ollamaSpeichern")
        } header: {
            Text("Ollama")
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                if let hint = model.addressHint { Text(hint) }
                Text("Auf dem iPhone läuft kein Ollama: Die Adresse zeigt auf einen Rechner, den das iPhone erreicht.")
            }
        }
    }

    private var accounts: some View {
        Section {
            if model.accounts.isEmpty {
                Text("Noch kein Konto eingerichtet.").foregroundStyle(.secondary)
            }
            ForEach(model.accounts, id: \.id) { account in
                let since = model.consents[account.id]
                VStack(alignment: .leading, spacing: 4) {
                    Toggle(isOn: Binding(get: { since != nil }, set: { on in Task { await model.setConsent(account.id, on) } })) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(account.beschriftung)
                            Text(account.adresse).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                    .disabled(model.source == .aus && since == nil)
                    .accessibilityIdentifier("einwilligung")
                    if let since, let target = targetSentence(model.source) {
                        Text("\(target) Eingeschaltet am \(Date(millisekunden: since).formatted(.dateTime.day().month(.wide).year().hour().minute().locale(Locale(identifier: "de_DE"))))."
                        )
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    }
                }
            }
        } header: {
            Text("Konten")
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text("Für welche Konten der Assistent Mails lesen darf. Er liest nur, wenn du in einem Gespräch „Zusammenfassen“ drückst.")
                if model.source == .aus { Text("Erst eine Quelle wählen.") }
            }
        }
    }
}
