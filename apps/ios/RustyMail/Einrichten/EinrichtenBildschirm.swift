import SwiftUI
@preconcurrency import RustyMailKern

/// Ein Konto einrichten. `erstes`: Es gibt noch keins, also auch kein Zurück.
struct EinrichtenBildschirm: View {
    @State private var modell: EinrichtenModell
    let fertig: () -> Void

    init(quelle: any KernQuelle, fertig: @escaping () -> Void) {
        _modell = State(initialValue: EinrichtenModell(quelle: quelle))
        self.fertig = fertig
    }

    var body: some View {
        Form {
            Section {
                HStack {
                    ForEach([Anbieter.google, .microsoft], id: \.self) { anbieter in
                        Button(anbieter == .google ? "Mit Google" : "Mit Microsoft") {
                            Task { await modell.mitAnbieter(anbieter) }
                        }
                        .buttonStyle(.bordered)
                        .frame(maxWidth: .infinity)
                    }
                }
            } footer: {
                Text("Oder mit Server und Passwort:")
            }

            Section("Konto") {
                Picker("Protokoll", selection: Binding(get: { modell.formular.protokoll }, set: { modell.protokollWaehlen($0) })) {
                    Text("IMAP").tag(Protokoll.imap)
                    Text("JMAP").tag(Protokoll.jmap)
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("protokoll")
                feld("Adresse", \.adresse, art: .emailAddress, kennung: "adresse")
                feld("Name (optional)", \.absendername, kennung: "absendername")
                SecureField("Passwort", text: bindung(\.passwort))
                    .textContentType(.password)
                    .accessibilityIdentifier("passwort")
                feld("Benutzer (leer: die Adresse)", \.benutzer, kennung: "benutzer")
            }

            let jmap = modell.formular.protokoll == .jmap
            Section(jmap ? "Server" : "Posteingang (IMAP)") {
                feld(jmap ? "Server" : "Server, z. B. imap.example.org", \.imapHost, art: .URL, kennung: "imapHost")
                feld("Port", \.imapPort, art: .numberPad, kennung: "imapPort")
                if !jmap {
                    Toggle("STARTTLS statt TLS", isOn: Binding(get: { modell.formular.starttls }, set: { modell.starttlsWaehlen($0) }))
                }
            }
            if !jmap {
                Section("Postausgang (SMTP)") {
                    feld("Server, z. B. smtp.example.org", \.smtpHost, art: .URL, kennung: "smtpHost")
                    feld("Port", \.smtpPort, art: .numberPad, kennung: "smtpPort")
                }
            }

            Section {
                Button {
                    // Die Tastatur weg: Was die Prüfung sagt, steht darunter.
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                    Task { await modell.anlegen() }
                } label: {
                    HStack {
                        Text(modell.laeuft ? "Prüfe die Verbindung …" : "Konto anlegen")
                        if modell.laeuft {
                            Spacer()
                            ProgressView()
                        }
                    }
                }
                .disabled(modell.laeuft)
                .accessibilityIdentifier("anlegen")
            } footer: {
                if let meldung = modell.meldung {
                    Text(meldung)
                        .foregroundStyle(.red)
                        .accessibilityIdentifier("einrichtenMeldung")
                }
            }
        }
        .navigationTitle("Konto einrichten")
        .alert(
            "Browser-Anmeldung",
            isPresented: Binding(get: { modell.anbieterHinweis != nil }, set: { if !$0 { modell.anbieterHinweis = nil } })
        ) {
            Button("Verstanden") { modell.anbieterHinweis = nil }
        } message: {
            Text(modell.anbieterHinweis ?? "")
        }
        .onChange(of: modell.fertig) { _, ist in
            if ist { fertig() }
        }
    }

    private func bindung(_ pfad: WritableKeyPath<Kontoformular, String>) -> Binding<String> {
        Binding(get: { modell.formular[keyPath: pfad] }, set: { wert in modell.aendern { $0[keyPath: pfad] = wert } })
    }

    private func feld(
        _ titel: String,
        _ pfad: WritableKeyPath<Kontoformular, String>,
        art: UIKeyboardType = .default,
        kennung: String
    ) -> some View {
        TextField(titel, text: bindung(pfad))
            .keyboardType(art)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .accessibilityIdentifier(kennung)
    }
}
