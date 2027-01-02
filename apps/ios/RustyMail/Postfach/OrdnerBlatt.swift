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
                    // A single account too: its button to sync is here.
                    if !modell.konten.isEmpty {
                        Section(T.accounts) {
                            if modell.noAccountInArea {
                                Text(T.noAccountInArea).foregroundStyle(.secondary)
                            }
                            ForEach(modell.shownAccounts, id: \.id, content: accountRow)
                        }
                    }
                    // No account, no folders, and no heading above nothing.
                    if !modell.noAccountInArea {
                        Section(modell.gewaehltesKonto?.label ?? T.folders) {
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
                    }
                    Section {
                        Button(T.addAccount, systemImage: "plus") {
                            schliessen()
                            kontoHinzufuegen()
                        }
                    }
                }
                .schemazeile(farben.formzeile)
                .listRowSeparatorTint(farben.linie)
            }
            .schemagrund(farben.formgrund)
            .safeAreaInset(edge: .top, spacing: 0) { AreaSwitch(modell: modell) }
            .navigationTitle(T.mailboxes)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(T.done) { schliessen() }
                }
            }
        }
    }
}

private extension OrdnerBlatt {
    func accountRow(_ konto: AccountInfo) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Button {
                    schliessen()
                    // The only account is open already.
                    if modell.konten.count > 1 {
                        Task { await modell.kontoWaehlen(konto.id) }
                    }
                } label: {
                    HStack {
                        Label(konto.label, systemImage: "person.crop.circle")
                        Spacer()
                        if modell.konten.count > 1, konto.id == modell.kontoId {
                            Image(systemName: "checkmark").foregroundStyle(.tint)
                        }
                    }
                    .contentShape(.rect)
                }
                SyncButton(account: konto.label, running: modell.syncingAccounts.contains(konto.id)) {
                    Task { await modell.syncAccount(konto.id) }
                }
                .accessibilityIdentifier("sync-\(konto.label)")
            }
            if let reason = modell.syncFailures[konto.id] {
                Label(reason, systemImage: "exclamationmark.triangle")
                    .font(.footnote)
                    .foregroundStyle(farben.warnung)
                    .accessibilityIdentifier("syncFailed-\(konto.label)")
            }
        }
        // Two buttons in one row: without a style of their own the list
        // would press both at once.
        .buttonStyle(.borderless)
    }
}

/// "Jetzt abgleichen" at the end of an account row; the arrows turn while it runs.
private struct SyncButton: View {
    let account: String
    let running: Bool
    let press: () -> Void

    var body: some View {
        Button(action: press) {
            Image(systemName: "arrow.trianglehead.2.clockwise")
                .symbolEffect(.rotate, options: .repeat(.continuous), isActive: running)
                .frame(minWidth: 44, minHeight: 32)
                .contentShape(.rect)
        }
        .disabled(running)
        .accessibilityLabel(T.syncAccountNow(account))
        .accessibilityValue(running ? T.syncing : "")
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
