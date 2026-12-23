import SwiftUI
import UniformTypeIdentifiers
@preconcurrency import RustyMailKern

/// Die Schreibmaske, als Blatt über allem. Schließen fragt nicht: Was in der
/// Maske stand, liegt danach als Entwurf auf dem Gerät. „Verwerfen“ ist ein
/// eigener Knopf.
struct SchreibenBildschirm: View {
    let umgebung: Umgebung
    @State private var modell: SchreibenModell
    @State private var writing: WritingAssistant
    @State private var verwerfenFragen = false
    @State private var nurTextFragen = false
    @State private var kopienOffen = false
    @State private var signaturZeigen = false
    @State private var choosingFiles = false
    @Environment(\.dismiss) private var schliessen
    @Environment(\.farben) private var farben
    @Environment(\.scenePhase) private var phase

    init(umgebung: Umgebung, auftrag: Schreibauftrag) {
        self.umgebung = umgebung
        let modell = SchreibenModell(quelle: umgebung.quelle, auftrag: auftrag)
        _modell = State(initialValue: modell)
        _writing = State(initialValue: WritingAssistant(quelle: umgebung.quelle, draft: modell))
    }

    var body: some View {
        NavigationStack {
            Group {
                if let inhalt = modell.inhalt {
                    VStack(spacing: 0) {
                        kopf(inhalt)
                        Divider()
                        if let origin = modell.suggestedBy {
                            SuggestionLabel(origin: origin, gaps: modell.gaps) { modell.closeSuggestionLabel() }
                        }
                        if modell.formatiert {
                            EditorFeld(steuerung: modell.editor, kennung: "text")
                        } else {
                            TextEditor(text: bindung(\.text))
                                .scrollContentBackground(farben.grund == nil ? .automatic : .hidden)
                                .padding(.horizontal, 12)
                                .accessibilityIdentifier("text")
                        }
                        if modell.messen {
                            Text(modell.editor.messwerte)
                                .font(.caption2.monospaced())
                                .accessibilityIdentifier("messung")
                        }
                    }
                } else if modell.meldung == nil {
                    ProgressView()
                } else {
                    ContentUnavailableView(T.composeUnavailable, systemImage: "exclamationmark.triangle")
                }
            }
            .background(farben.grund ?? .clear)
            .editorDialoge(modell.editor)
            .sheet(isPresented: $signaturZeigen) {
                if let signatur = modell.htmlSignatur {
                    NavigationStack {
                        SignaturAnsicht(signatur: signatur)
                            .padding()
                            .navigationTitle(T.signature)
                            .navigationBarTitleDisplayMode(.inline)
                            .toolbar { Button(T.done) { signaturZeigen = false } }
                    }
                    .presentationDetents([.medium])
                }
            }
            .sheet(isPresented: Binding(get: { writing.panel != nil }, set: { if !$0 { writing.close() } })) {
                if let panel = writing.panel {
                    WritingSheet(panel: panel, writing: writing, umgebung: umgebung)
                }
            }
            .navigationTitle(titel)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    // A symbol: beside the word „Schließen“ no title fits on a small iPhone.
                    Button(T.close, systemImage: "xmark") { schliessen() }
                        .accessibilityIdentifier("schliessen")
                }
                ToolbarItem(placement: .primaryAction) {
                    Button(T.attach, systemImage: "paperclip") { choosingFiles = true }
                        .disabled(modell.inhalt == nil || modell.attaching)
                        .accessibilityIdentifier("anhaengen")
                }
                ToolbarItem(placement: .primaryAction) {
                    Menu(T.more, systemImage: "ellipsis.circle") {
                        if writing.available, modell.inhalt != nil { WritingItems(writing: writing) }
                        Picker(T.writingMode, selection: Binding(
                            get: { modell.formatiert },
                            set: { neu in
                                if neu { modell.schreibweiseWechseln(formatiert: true) } else { nurTextFragen = true }
                            }
                        )) {
                            Label(T.formatted, systemImage: "textformat").tag(true)
                            Label(T.plainText, systemImage: "text.alignleft").tag(false)
                        }
                        .disabled(modell.inhalt == nil)
                        Button(T.discard, systemImage: "trash", role: .destructive) { verwerfenFragen = true }
                    }
                    .accessibilityIdentifier("mehr")
                }
                ToolbarItem(placement: .confirmationAction) {
                    if modell.laeuft {
                        ProgressView()
                    } else {
                        Sendeknopf { Task { await modell.senden() } }
                            .accessibilityIdentifier("senden")
                            .disabled(modell.inhalt == nil)
                    }
                }
            }
            .safeAreaInset(edge: .bottom) {
                if modell.revision != nil {
                    RevisionApplied(undo: { modell.undoRevision() }, gone: { modell.revisionShown() })
                }
                if let hinweis = modell.editor.hinweis {
                    Text(hinweis)
                        .font(.footnote)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.thinMaterial, in: RoundedRectangle(cornerRadius: 10))
                        .padding(.horizontal)
                        .onTapGesture { modell.editor.hinweis = nil }
                        .accessibilityIdentifier("editorHinweis")
                }
                if let meldung = modell.meldung {
                    Text(meldung)
                        .font(.footnote)
                        .foregroundStyle(farben.aufFehler)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(farben.fehler.opacity(0.85), in: RoundedRectangle(cornerRadius: 10))
                        .padding()
                        .accessibilityIdentifier("schreibenMeldung")
                }
            }
            .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
                switch result {
                case let .success(files): Task { await modell.attach(files) }
                case let .failure(error): modell.meldung = errorText(error)
                }
            }
            .confirmationDialog(T.writePlainQuestion, isPresented: $nurTextFragen, titleVisibility: .visible) {
                Button(T.plainText) { modell.schreibweiseWechseln(formatiert: false) }
            } message: {
                Text(T.plainTextLoses)
            }
            .confirmationDialog(T.draftDiscardQuestion, isPresented: $verwerfenFragen) {
                Button(T.discard, role: .destructive) { Task { await modell.verwerfen() } }
            }
            .alert(
                T.didTheMailArrive,
                isPresented: Binding(get: { modell.versandUnklarSeit != nil }, set: { _ in })
            ) {
                Button(T.yesItWasSent) { Task { await modell.versandKlaeren(gesendet: true) } }
                Button(T.noSendAgain) { Task { await modell.versandKlaeren(gesendet: false) } }
            } message: {
                Text(T.sendingBrokeOffUnclear)
            }
        }
        .interactiveDismissDisabled(modell.laeuft)
        .task { await modell.laden() }
        .task { await writing.refresh() }
        .onChange(of: writing.available) { _, available in
            modell.editor.assistantMenu = available ? writingMenu(writing) : nil
        }
        .onChange(of: modell.fertig) { _, fertig in
            if fertig {
                if let ergebnis = modell.ergebnis { umgebung.leiste.zeigen(ergebnis) }
                schliessen()
            }
        }
        .onChange(of: phase) { _, neu in
            if neu == .background { Task { await modell.sichernOderMelden() } }
        }
        .onDisappear { modell.schliessen() }
    }

    private var titel: String {
        switch modell.inhalt?.kind {
        case .reply?, .replyAll?: T.reply
        case .forward?: T.forward
        default: modell.fortgesetzt ? T.draft : T.newMailTitle
        }
    }

    /// Liest bei jedem Zugriff den Stand des Modells. Ein beim Zeichnen
    /// eingefangener Wert wäre beim nächsten Tastendruck schon alt — und
    /// schnelles Tippen verlöre Zeichen.
    private func bindung(_ pfad: WritableKeyPath<DraftContent, String>) -> Binding<String> {
        Binding(get: { modell.inhalt?[keyPath: pfad] ?? "" }, set: { neu in modell.aendern { $0[keyPath: pfad] = neu } })
    }

    /// Die Kopfzeilen. Kopie und Blindkopie stehen erst auf Wunsch da — auf
    /// einem kleinen Telefon bleibt sonst über der Tastatur kaum Platz zum Schreiben.
    @ViewBuilder
    private func kopf(_ inhalt: DraftContent) -> some View {
        feld(T.toField, \.to, kennung: "an")
        Divider().padding(.leading)
        if kopienOffen || !inhalt.cc.isEmpty || !inhalt.bcc.isEmpty {
            feld(T.cc, \.cc, kennung: "kopie")
            Divider().padding(.leading)
            feld(T.bcc, \.bcc, kennung: "blindkopie")
        } else {
            Button {
                kopienOffen = true
            } label: {
                Text(T.ccAndBcc)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal)
                    .padding(.vertical, 11)
            }
            .accessibilityIdentifier("kopienOeffnen")
        }
        Divider().padding(.leading)
        HStack {
            TextField(T.subject, text: bindung(\.subject))
                .accessibilityIdentifier("betreffFeld")
        }
        .padding(.horizontal)
        .padding(.vertical, 11)
        if !modell.attachments.isEmpty || modell.attaching {
            Divider().padding(.leading)
            DraftAttachments(attachments: modell.attachments, busy: modell.attaching) { id in
                Task { await modell.removeAttachment(id) }
            }
        }
        if modell.htmlSignatur != nil {
            Divider().padding(.leading)
            HStack {
                Toggle(T.attachSignature, isOn: Binding(get: { modell.inhalt?.withSignature ?? false }, set: { modell.signaturMitsenden($0) }))
                    .accessibilityIdentifier("signaturMitsenden")
                Button(T.viewSignature) { signaturZeigen = true }
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("signaturAnsehen")
            }
            .font(.subheadline)
            .padding(.horizontal)
            .padding(.vertical, 6)
        }
    }

    private func feld(_ titel: String, _ pfad: WritableKeyPath<DraftContent, String>, kennung: String) -> some View {
        HStack(spacing: 8) {
            Text(titel)
                .foregroundStyle(.secondary)
                .frame(minWidth: 52, alignment: .leading)
            TextField(titel, text: bindung(pfad))
                .keyboardType(.emailAddress)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityIdentifier(kennung)
        }
        .padding(.horizontal)
        .padding(.vertical, 11)
    }
}

/// „Senden“ in der Kopfleiste; in „Bienenstock“ auf Honig wie am Desktop.
private struct Sendeknopf: View {
    let senden: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        if let honig = farben.hauptknopf {
            knopf
                .foregroundStyle(farben.aufHauptknopf)
                .buttonStyle(.borderedProminent)
                .buttonBorderShape(.circle)
                .tint(honig)
        } else {
            knopf
        }
    }

    private var knopf: some View {
        Button(T.send, systemImage: "paperplane.fill", action: senden)
    }
}

/// The files going with the mail, side by side under the subject; the cross
/// takes one off again. Scrolls sideways so the text keeps its room.
private struct DraftAttachments: View {
    let attachments: [AttachmentInfo]
    let busy: Bool
    let remove: (String) -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(attachments, id: \.id) { attachment in
                    HStack(spacing: 6) {
                        Image(systemName: "paperclip").foregroundStyle(.secondary)
                        Text(attachment.fileName).lineLimit(1).truncationMode(.middle)
                        Text(dateigroesse(attachment.size))
                            .foregroundStyle(.secondary)
                        Button(T.removeItem(attachment.fileName), systemImage: "xmark.circle.fill") { remove(attachment.id) }
                            .labelStyle(.iconOnly)
                            .foregroundStyle(.secondary)
                            .buttonStyle(.borderless)
                            .accessibilityIdentifier("anhangEntfernen")
                    }
                    .font(.footnote)
                    .frame(maxWidth: 260)
                    .padding(.leading, 10)
                    .padding(.trailing, 6)
                    .padding(.vertical, 6)
                    .background(farben.flaeche, in: Capsule())
                    .accessibilityIdentifier("entwurfAnhang")
                }
                if busy { ProgressView().controlSize(.small) }
            }
            .padding(.horizontal)
            .padding(.vertical, 8)
        }
        .disabled(busy)
    }
}
