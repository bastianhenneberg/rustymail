import AuthenticationServices
import SwiftUI
@preconcurrency import RustyMailKern

/// Ein Konto einrichten. `erstes`: Es gibt noch keins, also auch kein Zurück.
struct EinrichtenBildschirm: View {
    @Environment(\.farben) private var farben
    @State private var modell: EinrichtenModell
    @Environment(\.webAuthenticationSession) private var webAuthenticationSession
    let fertig: () -> Void

    init(quelle: any KernQuelle, fertig: @escaping () -> Void) {
        _modell = State(initialValue: EinrichtenModell(quelle: quelle))
        self.fertig = fertig
    }

    var body: some View {
        Form {
            Group {
                Section {
                    if let anbieter = modell.imBrowser {
                        HStack(spacing: 12) {
                            ProgressView()
                            Text("Anmeldung bei \(name(anbieter)) im Browser …")
                        }
                        .accessibilityIdentifier("imBrowser")
                    } else {
                        HStack {
                            ForEach([Provider.google, .microsoft], id: \.self) { anbieter in
                                Button("Mit \(name(anbieter))") {
                                    Task { await modell.mitAnbieter(anbieter, browser: anmeldeseiteZeigen) }
                                }
                                .buttonStyle(.bordered)
                                .frame(maxWidth: .infinity)
                                .disabled(modell.laeuft)
                                .accessibilityIdentifier(anbieter == .google ? "mitGoogle" : "mitMicrosoft")
                            }
                        }
                    }
                    if let meldung = modell.anbieterMeldung {
                        Text(meldung)
                            .foregroundStyle(farben.fehler)
                            .accessibilityIdentifier("anbieterMeldung")
                    }
                } footer: {
                    Text("Oder mit Server und Passwort:")
                }

                Section("Konto") {
                    Picker("Protokoll", selection: Binding(get: { modell.formular.protokoll }, set: { modell.protokollWaehlen($0) })) {
                        Text("IMAP").tag(MailProtocol.imap)
                        Text("JMAP").tag(MailProtocol.jmap)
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
                    .disabled(modell.laeuft || modell.imBrowser != nil)
                    .accessibilityIdentifier("anlegen")
                } footer: {
                    if let meldung = modell.meldung {
                        Text(meldung)
                            .foregroundStyle(farben.fehler)
                            .accessibilityIdentifier("einrichtenMeldung")
                    }
                }
            }
            .schemazeile(farben.formzeile)
            .listRowSeparatorTint(farben.linie)
        }
        .schemagrund(farben.formgrund)
        .navigationTitle("Konto einrichten")
        .onChange(of: modell.fertig) { _, ist in
            if ist { fertig() }
        }
    }

    private func name(_ anbieter: Provider) -> String {
        anbieter == .google ? "Google" : "Microsoft"
    }

    /// Die Anmeldeseite in der `ASWebAuthenticationSession` — dem Browser des
    /// Systems, nicht einer eingebetteten WebView: Google lehnt die ab, und
    /// niemand sähe, wem er sein Passwort gibt. Flüchtig: keine Cookies aus
    /// Safari, also auch keine Rückfrage „… möchte sich anmelden“, und
    /// Microsoft fragt ohnehin nach dem Konto.
    private func anmeldeseiteZeigen(_ seite: URL) async throws {
        do {
            _ = try await webAuthenticationSession.authenticate(
                using: seite,
                callback: .customScheme(Rueckkehr.schema),
                preferredBrowserSession: .ephemeral,
                additionalHeaderFields: [:]
            )
        } catch let fehler as ASWebAuthenticationSessionError where fehler.code == .canceledLogin {
            throw CancellationError()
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
