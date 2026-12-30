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
                // First, because it applies to both ways below.
                AreaSection(area: $modell.area)

                Section {
                    if let anbieter = modell.imBrowser {
                        HStack(spacing: 12) {
                            ProgressView()
                            Text(T.signingInWithInBrowser(name(anbieter)))
                        }
                        .accessibilityIdentifier("imBrowser")
                    } else {
                        HStack {
                            ForEach([Provider.google, .microsoft], id: \.self) { anbieter in
                                Button(T.withProvider(name(anbieter))) {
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
                    Text(T.orWithServerAndPassword)
                }

                Section(T.account) {
                    Picker(T.protocol, selection: Binding(get: { modell.formular.protokoll }, set: { modell.protokollWaehlen($0) })) {
                        Text("IMAP").tag(MailProtocol.imap) // i18n: keep — protocol name
                        Text("JMAP").tag(MailProtocol.jmap) // i18n: keep — protocol name
                    }
                    .pickerStyle(.segmented)
                    .accessibilityIdentifier("protokoll")
                    feld(T.address, \.adresse, art: .emailAddress, kennung: "adresse")
                    feld(T.nameOptional, \.absendername, kennung: "absendername")
                    SecureField(T.password, text: bindung(\.passwort))
                        .textContentType(.password)
                        .accessibilityIdentifier("passwort")
                    feld(T.userEmptyIsAddress, \.benutzer, kennung: "benutzer")
                }

                let jmap = modell.formular.protokoll == .jmap
                Section(jmap ? T.server : T.incomingImap) {
                    feld(jmap ? T.server : T.serverExampleImap, \.imapHost, art: .URL, kennung: "imapHost")
                    feld(T.port, \.imapPort, art: .numberPad, kennung: "imapPort")
                    if !jmap {
                        Toggle(T.starttlsInsteadOfTls, isOn: Binding(get: { modell.formular.starttls }, set: { modell.starttlsWaehlen($0) }))
                    }
                }
                if !jmap {
                    Section(T.outgoingSmtp) {
                        feld(T.serverExampleSmtp, \.smtpHost, art: .URL, kennung: "smtpHost")
                        feld(T.port, \.smtpPort, art: .numberPad, kennung: "smtpPort")
                    }
                }

                Section {
                    Button {
                        // Die Tastatur weg: Was die Prüfung sagt, steht darunter.
                        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                        Task { await modell.anlegen() }
                    } label: {
                        HStack {
                            Text(modell.laeuft ? T.checkingConnection : T.createAccount)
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
        .navigationTitle(T.setUpAccount)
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
