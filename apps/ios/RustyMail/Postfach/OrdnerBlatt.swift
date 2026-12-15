import SwiftUI
@preconcurrency import RustyMailKern

/// Konten und Ordner zur Wahl, mit den Zahlen des Ungelesenen.
struct OrdnerBlatt: View {
    let modell: PostfachModell
    let kontoHinzufuegen: () -> Void
    @Environment(\.dismiss) private var schliessen

    var body: some View {
        NavigationStack {
            List {
                if modell.konten.count > 1 {
                    Section("Konten") {
                        ForEach(modell.konten, id: \.id) { konto in
                            Button {
                                schliessen()
                                Task { await modell.kontoWaehlen(konto.id) }
                            } label: {
                                HStack {
                                    Label(konto.beschriftung, systemImage: "person.crop.circle")
                                    Spacer()
                                    if konto.id == modell.kontoId {
                                        Image(systemName: "checkmark").foregroundStyle(.tint)
                                    }
                                }
                            }
                        }
                    }
                }
                Section(modell.gewaehltesKonto?.beschriftung ?? "Ordner") {
                    ForEach(modell.ordner, id: \.id) { ordner in
                        Button {
                            schliessen()
                            Task { await modell.ordnerWaehlen(ordner.id) }
                        } label: {
                            HStack {
                                Label(ordner.beschriftung, systemImage: symbol(ordner.rolle))
                                Spacer()
                                if ordner.ungelesen > 0 {
                                    Text("\(ordner.ungelesen)").foregroundStyle(.secondary)
                                }
                            }
                            .fontWeight(ordner.id == modell.ordnerId ? .semibold : .regular)
                        }
                        .accessibilityIdentifier("ordner-\(ordner.beschriftung)")
                    }
                }
                Section {
                    Button("Konto hinzufügen", systemImage: "plus") {
                        schliessen()
                        kontoHinzufuegen()
                    }
                }
            }
            .navigationTitle("Postfächer")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Fertig") { schliessen() }
                }
            }
        }
    }
}

func symbol(_ rolle: Ordnerrolle) -> String {
    switch rolle {
    case .eingang: "tray"
    case .gesendet: "paperplane"
    case .entwuerfe: "doc"
    case .papierkorb: "trash"
    case .spam: "xmark.bin"
    case .archiv: "archivebox"
    case .schlummern: "alarm"
    case .sonstiger: "folder"
    }
}
