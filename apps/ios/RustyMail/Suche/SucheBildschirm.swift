import SwiftUI
@preconcurrency import RustyMailKern

/// Suche über alle Ordner eines Kontos: beim Tippen im eigenen Bestand, beim
/// Server erst auf den Knopf oder die Suchtaste.
struct SucheBildschirm: View {
    @Environment(AppModell.self) private var app
    @State private var modell: SucheModell
    @Environment(\.farben) private var farben

    init(quelle: any KernQuelle, kontoId: String) {
        _modell = State(initialValue: SucheModell(quelle: quelle, kontoId: kontoId))
    }

    var body: some View {
        List {
            ForEach(Array(modell.treffer.enumerated()), id: \.offset) { _, treffer in
                Button {
                    let zeile = treffer.zeile
                    app.oeffnen(.gespraech(
                        ordnerId: treffer.ordnerId, threadId: zeile.threadId, betreff: zeile.betreff, markiert: zeile.markiert
                    ))
                } label: {
                    Trefferzeile(treffer: treffer)
                }
                .buttonStyle(.plain)
                .durchsichtigeZeile(farben.grund)
                .listRowSeparatorTint(farben.linie)
            }
            if !modell.abfrage.trimmingCharacters(in: .whitespaces).isEmpty {
                Section {
                    if modell.suchtAufDemServer {
                        HStack {
                            ProgressView()
                            Text("Suche auf dem Server …").foregroundStyle(.secondary)
                        }
                    } else if modell.nurLokal {
                        Button("Auch auf dem Server suchen", systemImage: "network") { modell.aufDemServerSuchen() }
                            .accessibilityIdentifier("serverSuche")
                    } else {
                        Text("Auf dem Server gesucht.").foregroundStyle(.secondary)
                    }
                    if !modell.nichtDurchsucht.isEmpty {
                        Text("Nicht durchsucht: " + modell.nichtDurchsucht.joined(separator: ", "))
                            .font(.footnote)
                            .foregroundStyle(farben.warnung)
                    }
                } footer: {
                    if let meldung = modell.meldung {
                        Text(meldung).foregroundStyle(farben.fehler)
                    }
                }
                .durchsichtigeZeile(farben.grund)
            }
        }
        .listStyle(.plain)
        .schemagrund(farben.grund)
        .overlay {
            if modell.nichtsGefunden, !modell.suchtAufDemServer {
                ContentUnavailableView.search(text: modell.abfrage)
                    .allowsHitTesting(false)
                    .padding(.bottom, 160)
            }
        }
        .searchable(
            text: Binding(get: { modell.abfrage }, set: { modell.eingeben($0) }),
            placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Betreff, Absender, Text"
        )
        .onSubmit(of: .search) { modell.aufDemServerSuchen() }
        .navigationTitle("Suche")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Ein Treffer: Betreff und Ausschnitt mit den gefundenen Stellen hervorgehoben.
private struct Trefferzeile: View {
    let treffer: Suchtreffer
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Absenderkreis(bild: treffer.zeile.absenderbild)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline) {
                    Text(beteiligteLesbar(treffer.zeile, entwurf: false))
                        .font(.subheadline.weight(treffer.zeile.ungelesen ? .bold : .regular))
                        .lineLimit(1)
                    if treffer.zeile.anzahl > 1 { MessageCount(count: treffer.zeile.anzahl) }
                    Spacer()
                    Text(kurzeZeit(treffer.zeile.letzteNachrichtAm))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Text(hervorgehoben(treffer.betreff.isEmpty ? [Textstueck(text: treffer.zeile.betreff, hervorgehoben: false)] : treffer.betreff))
                    .font(.subheadline)
                    .lineLimit(1)
                if !treffer.ausschnitt.isEmpty {
                    Text(hervorgehoben(treffer.ausschnitt))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
                Text(treffer.ordnerPfad)
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(.vertical, 2)
        .schemaschrift(farben)
        // Wie die Zeile im Postfach: der ganze Treffer, nicht nur sein Text (#1875).
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    private func hervorgehoben(_ stuecke: [Textstueck]) -> AttributedString {
        var text = AttributedString()
        for stueck in stuecke {
            var teil = AttributedString(stueck.text)
            if stueck.hervorgehoben {
                teil.inlinePresentationIntent = .stronglyEmphasized
                teil.backgroundColor = farben.treffergrund
                teil.foregroundColor = farben.trefferschrift
            }
            text += teil
        }
        return text
    }
}
