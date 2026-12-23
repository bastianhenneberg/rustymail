import SwiftUI
@preconcurrency import RustyMailKern

/// Konten, Lesen und Darstellung. Benachrichtigungen gibt es auf dem iPhone in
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
                Section {
                    Picker("Gespräch", selection: Binding(get: { umgebung.reading.order }, set: { umgebung.reading.set($0) })) {
                        ForEach(TimeOrder.allCases, id: \.self) { order in
                            Text(order.name).tag(order)
                        }
                    }
                    .accessibilityIdentifier("reihenfolge")
                    Picker("Mailschrift", selection: Binding(get: { umgebung.reading.font }, set: { umgebung.reading.set($0) })) {
                        ForEach(GenericFamily.allCases, id: \.self) { family in
                            Text(family.name).tag(family)
                        }
                    }
                    .accessibilityIdentifier("mailschrift")
                    Button {
                        app.oeffnen(.imageApprovals)
                    } label: {
                        LabeledContent("Bilder automatisch laden") {
                            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                        }
                    }
                    .foregroundStyle(.primary)
                    .accessibilityIdentifier("bilderfreigaben")
                } header: {
                    Text("Lesen")
                } footer: {
                    Text("Gilt für alle Konten auf diesem Gerät. Die Mailschrift gilt für Mails, die selbst keine Schrift festlegen.")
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
