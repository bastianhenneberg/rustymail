import SwiftUI
@preconcurrency import RustyMailKern

/// Konten und Darstellung. Benachrichtigungen gibt es auf dem iPhone in
/// dieser Runde nicht: Ohne Push weckt iOS die App nicht für neue Post.
struct EinstellungenBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @Environment(\.farben) private var farben
    @State private var konten: [KontoAnsicht] = []

    var body: some View {
        Form {
            Group {
                Section("Konten") {
                    ForEach(konten, id: \.id) { konto in
                        Button {
                            app.oeffnen(.konto(kontoId: konto.id))
                        } label: {
                            VStack(alignment: .leading) {
                                Text(konto.beschriftung)
                                if konto.adresse != konto.beschriftung {
                                    Text(konto.adresse).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                        }
                        .foregroundStyle(.primary)
                    }
                    Button("Konto hinzufügen", systemImage: "plus") { app.oeffnen(.einrichten) }
                }
                Section("Darstellung") {
                    Picker("Darstellung", selection: Binding(get: { umgebung.darstellung.modus }, set: { umgebung.darstellung.setzen($0) })) {
                        ForEach(Modus.allCases, id: \.self) { modus in
                            Text(modus.name).tag(modus)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                    .accessibilityIdentifier("darstellung")
                }
                Section("Farbschema") {
                    Picker("Farbschema", selection: Binding(get: { umgebung.darstellung.schema }, set: { umgebung.darstellung.setzen($0) })) {
                        ForEach(Farbschema.allCases, id: \.self) { schema in
                            Text(schema.name).tag(schema)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                    .accessibilityIdentifier("farbschema")
                }
            }
            .schemazeile(farben.formzeile)
            .listRowSeparatorTint(farben.linie)
        }
        .schemagrund(farben.formgrund)
        .navigationTitle("Einstellungen")
        .task {
            // Bei jedem Erscheinen neu: zurück aus einem Konto, das sich geändert hat.
            if let neu = try? await umgebung.quelle.kern().konten() { konten = neu }
        }
    }
}
