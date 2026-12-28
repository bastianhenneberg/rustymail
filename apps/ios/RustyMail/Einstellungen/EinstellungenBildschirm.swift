import SwiftUI
@preconcurrency import RustyMailKern

/// Konten, Lesen und Darstellung. Benachrichtigungen gibt es auf dem iPhone in
/// dieser Runde nicht: Ohne Push weckt iOS die App nicht für neue Post.
struct EinstellungenBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @Environment(\.farben) private var farben
    @State private var konten: [AccountInfo] = []
    @State private var assistantSource: AssistantSource?

    var body: some View {
        Form {
            Group {
                Section(T.accounts) {
                    ForEach(konten, id: \.id) { konto in
                        Button {
                            app.oeffnen(.konto(kontoId: konto.id))
                        } label: {
                            VStack(alignment: .leading) {
                                Text(konto.label)
                                if konto.address != konto.label {
                                    Text(konto.address).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                        }
                        .foregroundStyle(.primary)
                    }
                    Button(T.addAccount, systemImage: "plus") { app.oeffnen(.einrichten) }
                }
                Section(T.appearance) {
                    Picker(T.appearance, selection: Binding(get: { umgebung.darstellung.modus }, set: { umgebung.darstellung.setzen($0) })) {
                        ForEach(Modus.allCases, id: \.self) { modus in
                            Text(modus.name).tag(modus)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                    .accessibilityIdentifier("darstellung")
                }
                Section(T.colorScheme) {
                    Picker(T.colorScheme, selection: Binding(get: { umgebung.darstellung.schema }, set: { umgebung.darstellung.setzen($0) })) {
                        ForEach(Farbschema.allCases, id: \.self) { schema in
                            Text(schema.name).tag(schema)
                        }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                    .accessibilityIdentifier("farbschema")
                }
                Section {
                    Picker(T.conversationOrder, selection: Binding(get: { umgebung.reading.order }, set: { umgebung.reading.set($0) })) {
                        ForEach(TimeOrder.allCases, id: \.self) { order in
                            Text(order.name).tag(order)
                        }
                    }
                    .accessibilityIdentifier("reihenfolge")
                    Picker(T.attachmentsPlace, selection: Binding(get: { umgebung.reading.attachments }, set: { umgebung.reading.set($0) })) {
                        ForEach(AttachmentPlace.allCases, id: \.self) { place in
                            Text(place.name).tag(place)
                        }
                    }
                    .accessibilityIdentifier("attachmentPlace")
                    Picker(T.mailFontShort, selection: Binding(get: { umgebung.reading.font }, set: { umgebung.reading.set($0) })) {
                        ForEach(GenericFamily.allCases, id: \.self) { family in
                            Text(family.name).tag(family)
                        }
                    }
                    .accessibilityIdentifier("mailschrift")
                    Button {
                        app.oeffnen(.imageApprovals)
                    } label: {
                        LabeledContent(T.loadImagesAutomatically) {
                            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                        }
                    }
                    .foregroundStyle(.primary)
                    .accessibilityIdentifier("bilderfreigaben")
                } header: {
                    Text(T.reading)
                } footer: {
                    Text(T.readingSettingsExplained)
                }
                Section {
                    Button {
                        app.oeffnen(.assistant)
                    } label: {
                        LabeledContent(T.assistant) {
                            HStack(spacing: 6) {
                                Text(assistantSource.map { SourceChoice($0).name } ?? "")
                                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                            }
                        }
                    }
                    .foregroundStyle(.primary)
                    .accessibilityIdentifier("assistent")
                } footer: {
                    Text(T.assistantSettingsHint)
                }
            }
            .schemazeile(farben.formzeile)
            .listRowSeparatorTint(farben.linie)
        }
        .schemagrund(farben.formgrund)
        .navigationTitle(T.settings)
        .task {
            // Bei jedem Erscheinen neu: zurück aus einem Konto, das sich geändert hat.
            if let neu = try? await umgebung.quelle.kern().konten() { konten = neu }
            assistantSource = try? await umgebung.quelle.kern().assistentEinstellung()
        }
    }
}
