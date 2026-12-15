import SwiftUI
@preconcurrency import RustyMailKern

/// Ein Konto: Name, Signatur, Server und Passwort — und Entfernen.
struct KontoBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @State private var modell: KontoModell
    @State private var entfernenFragen = false

    init(umgebung: Umgebung, kontoId: String) {
        self.umgebung = umgebung
        _modell = State(initialValue: KontoModell(quelle: umgebung.quelle, kontoId: kontoId))
    }

    var body: some View {
        Form {
            if let formular = modell.formular {
                Section("Name") {
                    TextField("Name des Kontos", text: $modell.beschriftung)
                    TextField("Absendername", text: bindung(\.absendername))
                }
                Section {
                    TextEditor(text: $modell.signatur)
                        .frame(minHeight: 90)
                        .accessibilityIdentifier("signatur")
                } header: {
                    Text("Signatur")
                } footer: {
                    Text("Steht unter neuen Mails und über dem Zitat, mit dem Trenner „-- “.")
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
                        Text(meldung).foregroundStyle(.red)
                    }
                }
            } else if let meldung = modell.meldung {
                Text(meldung).foregroundStyle(.red)
            } else {
                ProgressView()
            }
        }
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
