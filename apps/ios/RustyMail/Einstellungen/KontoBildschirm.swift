import SwiftUI
import UniformTypeIdentifiers
@preconcurrency import RustyMailKern

/// Ein Konto: Name, Signatur, Server und Passwort — und Entfernen.
struct KontoBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @Environment(\.farben) private var farben
    @State private var modell: KontoModell
    @State private var entfernenFragen = false
    @State private var htmlEinfuegen = false
    @State private var htmlQuelle = ""
    @State private var dateiWaehlen = false

    init(umgebung: Umgebung, kontoId: String) {
        self.umgebung = umgebung
        _modell = State(initialValue: KontoModell(quelle: umgebung.quelle, kontoId: kontoId))
    }

    var body: some View {
        Form {
            Group {
                if let formular = modell.formular {
                    Section(T.name) {
                        TextField(T.accountName, text: $modell.beschriftung)
                        TextField(T.senderName, text: bindung(\.absendername))
                    }
                    AreaSection(area: $modell.area)
                    Section {
                        Picker(T.newMails, selection: $modell.formatiert) {
                            Text(T.formatted).tag(true)
                            Text(T.plainText).tag(false)
                        }
                        .accessibilityIdentifier("schreibweise")
                    } header: {
                        Text(T.compose)
                    } footer: {
                        Text(T.newMailsFormatExplained)
                    }
                    Section {
                        Picker(T.signature, selection: $modell.signatureKind) {
                            Text(T.text).tag(SignatureKind.text)
                            Text(T.formatted).tag(SignatureKind.html)
                        }
                        .pickerStyle(.segmented)
                        .listRowSeparator(.hidden)
                        .accessibilityIdentifier("signaturArt")
                        if modell.signatureKind == .text {
                            TextField(T.signatureHint, text: $modell.plainSignature, axis: .vertical)
                                .lineLimit(4...12)
                                .accessibilityIdentifier("signaturText")
                        } else {
                            EditorFeld(steuerung: modell.signaturEditor, kennung: "signatur")
                                .frame(minHeight: 180)
                                .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                        }
                        // In both: an imported signature is formatted, and the account switches to it.
                        Menu {
                            Button(T.insertHtmlEllipsis, systemImage: "chevron.left.forwardslash.chevron.right") { htmlEinfuegen = true }
                            Button(T.loadFromFile, systemImage: "doc") { dateiWaehlen = true }
                        } label: {
                            Label(T.importSignature, systemImage: "square.and.arrow.down")
                        }
                        .accessibilityIdentifier("signaturImport")
                        if modell.signatureKind == .html, modell.fremdeBilder > 0 {
                            Button(T.takeOverForeignImages(Int(modell.fremdeBilder))) {
                                Task { await modell.signaturBilderUebernehmen() }
                            }
                        }
                    } header: {
                        Text(T.signature)
                    } footer: {
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(modell.signaturHinweise, id: \.self) { hinweis in
                                Text(hinweis)
                            }
                            Text(T.signatureExplained)
                        }
                    }
                    if modell.browseranmeldung {
                        Section(T.server) {
                            Text(T.signedInViaBrowser)
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        Section(formular.protokoll == .jmap ? T.serverJmap : T.incomingImap) {
                            TextField(T.address, text: bindung(\.adresse))
                                .keyboardType(.emailAddress).textInputAutocapitalization(.never)
                            TextField(T.userEmptyIsAddress, text: bindung(\.benutzer))
                                .textInputAutocapitalization(.never)
                            TextField(T.server, text: bindung(\.imapHost))
                                .keyboardType(.URL).textInputAutocapitalization(.never)
                            TextField(T.port, text: bindung(\.imapPort))
                                .keyboardType(.numberPad)
                            SecureField(T.newPasswordKeep, text: bindung(\.passwort))
                        }
                        if formular.protokoll == .imap {
                            Section(T.outgoingSmtp) {
                                TextField(T.server, text: bindung(\.smtpHost))
                                    .keyboardType(.URL).textInputAutocapitalization(.never)
                                TextField(T.port, text: bindung(\.smtpPort))
                                    .keyboardType(.numberPad)
                            }
                        }
                    }
                    Section {
                        Button(T.removeAccount, role: .destructive) { entfernenFragen = true }
                    } footer: {
                        if let meldung = modell.meldung {
                            Text(meldung).foregroundStyle(farben.fehler)
                        }
                    }
                } else if let meldung = modell.meldung {
                    Text(meldung).foregroundStyle(farben.fehler)
                } else {
                    ProgressView()
                }
            }
            .schemazeile(farben.formzeile)
            .listRowSeparatorTint(farben.linie)
        }
        .schemagrund(farben.formgrund)
        .navigationTitle(modell.beschriftung.isEmpty ? T.account : modell.beschriftung)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                if modell.laeuft {
                    ProgressView()
                } else {
                    Button(T.saveAccount) { Task { await modell.speichern() } }
                        .disabled(modell.formular == nil)
                }
            }
        }
        .editorDialoge(modell.signaturEditor)
        .sheet(isPresented: $htmlEinfuegen) {
            HtmlQuelleBlatt(quelle: $htmlQuelle) { html in
                htmlEinfuegen = false
                htmlQuelle = ""
                guard let html else { return }
                Task { await modell.signaturHtmlEinsetzen(html) }
            }
        }
        .fileImporter(isPresented: $dateiWaehlen, allowedContentTypes: [.html, .plainText]) { ergebnis in
            guard case let .success(adresse) = ergebnis else { return }
            let zugriff = adresse.startAccessingSecurityScopedResource()
            defer { if zugriff { adresse.stopAccessingSecurityScopedResource() } }
            guard let daten = try? Data(contentsOf: adresse) else {
                modell.meldung = T.fileUnreadable
                return
            }
            let html = String(data: daten, encoding: .utf8) ?? String(decoding: daten, as: UTF8.self)
            Task { await modell.signaturHtmlEinsetzen(html) }
        }
        .confirmationDialog(T.removeAccountQuestion, isPresented: $entfernenFragen) {
            Button(T.remove, role: .destructive) { Task { await modell.entfernen() } }
        } message: {
            Text(T.removeAccountExplained)
        }
        .task { await modell.laden() }
        .onChange(of: modell.fertig) { _, fertig in
            guard let fertig else { return }
            // Eine geänderte Verbindung braucht eine neue Beobachtung, ein entferntes Konto keine mehr.
            umgebung.wache.kontenGeaendert(neuStarten: modell.kontoId)
            if fertig == .entfernt {
                Task { await app.kontoEntfernt() }
            } else {
                app.zurueck()
            }
        }
    }

    /// Liest bei jedem Zugriff den Stand des Modells, nicht den beim Zeichnen.
    private func bindung(_ pfad: WritableKeyPath<Kontoformular, String>) -> Binding<String> {
        Binding(get: { modell.formular?[keyPath: pfad] ?? "" }, set: { neu in modell.aendern { $0[keyPath: pfad] = neu } })
    }
}

/// Die HTML-Quelle einer Signatur zum Einfügen. Das Feld hat beim Öffnen
/// den Fokus: Wer das Blatt öffnet, will einfügen.
private struct HtmlQuelleBlatt: View {
    @Binding var quelle: String
    /// `nil` heisst abgebrochen.
    let fertig: (String?) -> Void
    @FocusState private var fokus: Bool

    var body: some View {
        NavigationStack {
            TextEditor(text: $quelle)
                .font(.footnote.monospaced())
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($fokus)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(.horizontal, 8)
                .accessibilityIdentifier("htmlQuelle")
                .navigationTitle(T.insertHtml)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(T.cancel) { fertig(nil) }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(T.apply) { fertig(quelle) }
                            .disabled(quelle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                            .accessibilityIdentifier("htmlUebernehmen")
                    }
                }
                .task {
                    // Erst nach dem Einfahren: vorher nimmt das Feld den Fokus nicht an.
                    try? await Task.sleep(for: .milliseconds(400))
                    fokus = true
                }
        }
    }
}
