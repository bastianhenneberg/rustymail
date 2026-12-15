import SwiftUI
@preconcurrency import RustyMailKern

/// Die Schreibmaske, als Blatt über allem. Schließen fragt nicht: Was in der
/// Maske stand, liegt danach als Entwurf auf dem Gerät. „Verwerfen“ ist ein
/// eigener Knopf.
struct SchreibenBildschirm: View {
    let umgebung: Umgebung
    @State private var modell: SchreibenModell
    @State private var verwerfenFragen = false
    @Environment(\.dismiss) private var schliessen
    @Environment(\.scenePhase) private var phase

    init(umgebung: Umgebung, auftrag: Schreibauftrag) {
        self.umgebung = umgebung
        _modell = State(initialValue: SchreibenModell(quelle: umgebung.quelle, auftrag: auftrag))
    }

    var body: some View {
        NavigationStack {
            Group {
                if modell.inhalt != nil {
                    Form {
                        Section {
                            feld("An", \.an, kennung: "an")
                            feld("Kopie", \.kopie, kennung: "kopie")
                            feld("Blindkopie", \.blindkopie, kennung: "blindkopie")
                            TextField("Betreff", text: bindung(\.betreff))
                                .accessibilityIdentifier("betreffFeld")
                        }
                        Section {
                            TextEditor(text: bindung(\.text))
                                .frame(minHeight: 280)
                                .accessibilityIdentifier("text")
                        }
                    }
                } else if modell.meldung == nil {
                    ProgressView()
                } else {
                    ContentUnavailableView("Schreiben geht gerade nicht", systemImage: "exclamationmark.triangle")
                }
            }
            .navigationTitle(titel)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Schließen") { schliessen() }
                        .accessibilityIdentifier("schliessen")
                }
                ToolbarItem(placement: .primaryAction) {
                    Menu("Mehr", systemImage: "ellipsis.circle") {
                        Button("Verwerfen", systemImage: "trash", role: .destructive) { verwerfenFragen = true }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if modell.laeuft {
                        ProgressView()
                    } else {
                        Button("Senden", systemImage: "paperplane.fill") {
                            Task { await modell.senden() }
                        }
                        .accessibilityIdentifier("senden")
                        .disabled(modell.inhalt == nil)
                    }
                }
            }
            .safeAreaInset(edge: .bottom) {
                if let meldung = modell.meldung {
                    Text(meldung)
                        .font(.footnote)
                        .foregroundStyle(.white)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.red.opacity(0.85), in: RoundedRectangle(cornerRadius: 10))
                        .padding()
                        .accessibilityIdentifier("schreibenMeldung")
                }
            }
            .confirmationDialog("Entwurf verwerfen?", isPresented: $verwerfenFragen) {
                Button("Verwerfen", role: .destructive) { Task { await modell.verwerfen() } }
            }
            .alert(
                "Ist die Mail angekommen?",
                isPresented: Binding(get: { modell.versandUnklarSeit != nil }, set: { _ in })
            ) {
                Button("Ja, sie ist gesendet") { Task { await modell.versandKlaeren(gesendet: true) } }
                Button("Nein, noch einmal senden") { Task { await modell.versandKlaeren(gesendet: false) } }
            } message: {
                Text("Beim letzten Versuch brach der Versand ab, und ob die Mail draussen ist, ist unklar. "
                    + "In „Gesendet“ lag sie nicht.")
            }
        }
        .interactiveDismissDisabled(modell.laeuft)
        .task { await modell.laden() }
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
        switch modell.inhalt?.art {
        case .antworten?, .allenAntworten?: "Antworten"
        case .weiterleiten?: "Weiterleiten"
        default: modell.fortgesetzt ? "Entwurf" : "Neue Nachricht"
        }
    }

    /// Liest bei jedem Zugriff den Stand des Modells. Ein beim Zeichnen
    /// eingefangener Wert wäre beim nächsten Tastendruck schon alt — und
    /// schnelles Tippen verlöre Zeichen.
    private func bindung(_ pfad: WritableKeyPath<Entwurfsinhalt, String>) -> Binding<String> {
        Binding(get: { modell.inhalt?[keyPath: pfad] ?? "" }, set: { neu in modell.aendern { $0[keyPath: pfad] = neu } })
    }

    private func feld(_ titel: String, _ pfad: WritableKeyPath<Entwurfsinhalt, String>, kennung: String) -> some View {
        LabeledContent(titel) {
            TextField(titel, text: bindung(pfad))
                .keyboardType(.emailAddress)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityIdentifier(kennung)
        }
    }
}
