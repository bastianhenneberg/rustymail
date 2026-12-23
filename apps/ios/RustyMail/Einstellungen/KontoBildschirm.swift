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
                    Section("Name") {
                        TextField("Name des Kontos", text: $modell.beschriftung)
                        TextField("Absendername", text: bindung(\.absendername))
                    }
                    Section {
                        Picker("Neue Mails", selection: $modell.formatiert) {
                            Text("Formatiert").tag(true)
                            Text("Nur Text").tag(false)
                        }
                        .accessibilityIdentifier("schreibweise")
                    } header: {
                        Text("Schreiben")
                    } footer: {
                        Text("Gilt für die nächste neue Mail. In jeder Mail lässt es sich unter „Mehr“ umstellen.")
                    }
                    Section {
                        Picker("Signatur", selection: $modell.signatureKind) {
                            Text("Text").tag(SignatureKind.text)
                            Text("Formatiert").tag(SignatureKind.html)
                        }
                        .pickerStyle(.segmented)
                        .listRowSeparator(.hidden)
                        .accessibilityIdentifier("signaturArt")
                        if modell.signatureKind == .text {
                            TextField("Unter jeder neuen Mail (leer: keine)", text: $modell.plainSignature, axis: .vertical)
                                .lineLimit(4...12)
                                .accessibilityIdentifier("signaturText")
                        } else {
                            EditorFeld(steuerung: modell.signaturEditor, kennung: "signatur")
                                .frame(minHeight: 180)
                                .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                        }
                        // In both: an imported signature is formatted, and the account switches to it.
                        Menu {
                            Button("HTML einfügen …", systemImage: "chevron.left.forwardslash.chevron.right") { htmlEinfuegen = true }
                            Button("Aus Datei laden …", systemImage: "doc") { dateiWaehlen = true }
                        } label: {
                            Label("Signatur importieren", systemImage: "square.and.arrow.down")
                        }
                        .accessibilityIdentifier("signaturImport")
                        if modell.signatureKind == .html, modell.fremdeBilder > 0 {
                            Button("\(modell.fremdeBilder) Bild(er) von fremden Servern übernehmen") {
                                Task { await modell.signaturBilderUebernehmen() }
                            }
                        }
                    } header: {
                        Text("Signatur")
                    } footer: {
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(modell.signaturHinweise, id: \.self) { hinweis in
                                Text(hinweis)
                            }
                            Text("Steht unter neuen Mails und über dem Zitat. Tabellen aus einer importierten Signatur bleiben genau so erhalten; sie sind umrandet und nur als Ganzes zu löschen.")
                        }
                    }
                    if modell.browseranmeldung {
                        Section("Server") {
                            Text("Angemeldet über den Browser — Server und Passwort verwaltet der Anbieter.")
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        Section(formular.protokoll == .jmap ? "Server (JMAP)" : "Posteingang (IMAP)") {
                            TextField("Adresse", text: bindung(\.adresse))
                                .keyboardType(.emailAddress).textInputAutocapitalization(.never)
                            TextField("Benutzer (leer: die Adresse)", text: bindung(\.benutzer))
                                .textInputAutocapitalization(.never)
                            TextField("Server", text: bindung(\.imapHost))
                                .keyboardType(.URL).textInputAutocapitalization(.never)
                            TextField("Port", text: bindung(\.imapPort))
                                .keyboardType(.numberPad)
                            SecureField("Neues Passwort (leer: bleibt)", text: bindung(\.passwort))
                        }
                        if formular.protokoll == .imap {
                            Section("Postausgang (SMTP)") {
                                TextField("Server", text: bindung(\.smtpHost))
                                    .keyboardType(.URL).textInputAutocapitalization(.never)
                                TextField("Port", text: bindung(\.smtpPort))
                                    .keyboardType(.numberPad)
                            }
                        }
                    }
                    Section {
                        Button("Konto entfernen", role: .destructive) { entfernenFragen = true }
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
        .navigationTitle(modell.beschriftung.isEmpty ? "Konto" : modell.beschriftung)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                if modell.laeuft {
                    ProgressView()
                } else {
                    Button("Sichern") { Task { await modell.speichern() } }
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
                modell.meldung = "Die Datei ließ sich nicht lesen."
                return
            }
            let html = String(data: daten, encoding: .utf8) ?? String(decoding: daten, as: UTF8.self)
            Task { await modell.signaturHtmlEinsetzen(html) }
        }
        .confirmationDialog("Konto entfernen?", isPresented: $entfernenFragen) {
            Button("Entfernen", role: .destructive) { Task { await modell.entfernen() } }
        } message: {
            Text("Die Post bleibt beim Server. Auf diesem Gerät verschwinden Bestand, Entwürfe und das Passwort.")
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
                .navigationTitle("HTML einfügen")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Abbrechen") { fertig(nil) }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Übernehmen") { fertig(quelle) }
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
