import SwiftUI

/// Settings → Lesen → “Bilder automatisch laden”: the senders whose images
/// load without asking, as on the desktop and Android. Added in a mail
/// (“Immer von … laden”), removed here or there. They hold for every account
/// on this device; the core keeps them (`bilderfreigaben`).
struct ImageApprovalsScreen: View {
    let umgebung: Umgebung
    @Environment(\.farben) private var farben
    @State private var senders: [String] = []
    @State private var loaded = false

    var body: some View {
        Form {
            Section {
                ForEach(senders, id: \.self) { sender in
                    Text(sender)
                        .swipeActions {
                            Button("Entfernen", systemImage: "trash", role: .destructive) {
                                Task { await remove(sender) }
                            }
                        }
                        .accessibilityIdentifier("freigabe")
                }
                .onDelete { stellen in
                    let weg = stellen.map { senders[$0] }
                    Task { for sender in weg { await remove(sender) } }
                }
            } footer: {
                Text(senders.isEmpty
                    ? "Noch kein Absender. In einer Mail mit gesperrten Bildern: „Immer von … laden“."
                    : "Diese Absender erfahren, wann du ihre Mails öffnest.")
            }
            .schemazeile(farben.formzeile)
            .listRowSeparatorTint(farben.linie)
        }
        .schemagrund(farben.formgrund)
        .overlay { if !loaded { ProgressView() } }
        .navigationTitle("Bilder automatisch laden")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { if !senders.isEmpty { EditButton() } }
        .task { await load() }
    }

    private func load() async {
        do {
            senders = try await umgebung.quelle.kern().bilderfreigaben()
        } catch {
            umgebung.leiste.zeigen(alsMeldung(error))
        }
        loaded = true
    }

    private func remove(_ sender: String) async {
        do {
            try await umgebung.quelle.kern().bilderfreigabeEntfernen(absender: sender)
            senders.removeAll { $0 == sender }
        } catch {
            umgebung.leiste.zeigen(alsMeldung(error))
        }
    }
}
