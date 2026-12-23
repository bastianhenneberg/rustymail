import SwiftUI
@preconcurrency import RustyMailKern

/// Konten und Ordner zur Wahl, mit den Zahlen des Ungelesenen.
struct OrdnerBlatt: View {
    let modell: PostfachModell
    let kontoHinzufuegen: () -> Void
    @Environment(\.dismiss) private var schliessen
    @Environment(\.farben) private var farben

    var body: some View {
        NavigationStack {
            List {
                Group {
                    if modell.konten.count > 1 {
                        Section("Konten") {
                            ForEach(modell.konten, id: \.id) { konto in
                                Button {
                                    schliessen()
                                    Task { await modell.kontoWaehlen(konto.id) }
                                } label: {
                                    HStack {
                                        Label(konto.label, systemImage: "person.crop.circle")
                                        Spacer()
                                        if konto.id == modell.kontoId {
                                            Image(systemName: "checkmark").foregroundStyle(.tint)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Section(modell.gewaehltesKonto?.label ?? "Ordner") {
                        ForEach(folderTree(modell.ordner), id: \.folder.id) { entry in
                            let ordner = entry.folder
                            Button {
                                schliessen()
                                Task { await modell.ordnerWaehlen(ordner.id) }
                            } label: {
                                HStack {
                                    Label(ordner.label, systemImage: symbol(ordner.role))
                                        // A subfolder one step in under its parent.
                                        .padding(.leading, CGFloat(entry.level) * 20)
                                    Spacer()
                                    if ordner.unread > 0 {
                                        Zaehler(anzahl: ordner.unread)
                                    }
                                }
                                .fontWeight(ordner.id == modell.ordnerId ? .semibold : .regular)
                            }
                            .accessibilityIdentifier("ordner-\(ordner.label)")
                        }
                    }
                    Section {
                        Button("Konto hinzufügen", systemImage: "plus") {
                            schliessen()
                            kontoHinzufuegen()
                        }
                    }
                }
                .schemazeile(farben.formzeile)
                .listRowSeparatorTint(farben.linie)
            }
            .schemagrund(farben.formgrund)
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

/// Wie viele ungelesen sind — in „Bienenstock“ auf Honig.
private struct Zaehler: View {
    let anzahl: UInt32
    @Environment(\.farben) private var farben

    var body: some View {
        if let grund = farben.zaehler {
            Text("\(anzahl)")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(farben.aufHauptknopf)
                .padding(.horizontal, 8)
                .padding(.vertical, 2)
                .background(grund, in: Capsule())
        } else {
            Text("\(anzahl)").foregroundStyle(.secondary)
        }
    }
}

func symbol(_ rolle: FolderRole) -> String {
    switch rolle {
    case .inbox: "tray"
    case .sent: "paperplane"
    case .drafts: "doc"
    case .trash: "trash"
    case .spam: "xmark.bin"
    case .archive: "archivebox"
    case .snoozed: "alarm"
    case .other: "folder"
    }
}
