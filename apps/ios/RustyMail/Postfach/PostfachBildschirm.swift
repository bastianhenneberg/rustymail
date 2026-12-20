import SwiftUI
@preconcurrency import RustyMailKern

/// Die Gesprächsliste eines Ordners. Wischen nach rechts archiviert, nach
/// links löscht (in „Entwürfe“: verwirft); beides mit Rückgängig in der
/// Leiste. Langer Druck: Schlummern und Verschieben.
struct PostfachBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @State private var modell: PostfachModell
    @State private var ordnerOffen = false
    @State private var schlummerTagFuer: [String]?
    @State private var erschienen = false

    @Environment(\.farben) private var farben

    init(umgebung: Umgebung) {
        self.umgebung = umgebung
        _modell = State(initialValue: PostfachModell(
            quelle: umgebung.quelle,
            zeigen: { kontoId, ordnerId in umgebung.wache.ordnerZeigen(kontoId: kontoId, ordnerId: ordnerId) },
            melden: { umgebung.leiste.zeigen($0) }
        ))
    }

    var body: some View {
        List {
            if let hinweis = kontoHinweis {
                Section {
                    Label(hinweis, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(farben.warnung)
                        .font(.footnote)
                }
            }
            ForEach(modell.zeilen, id: \.threadId) { zeile in
                Button {
                    oeffnen(zeile)
                } label: {
                    Zeile(zeile: zeile, entwurf: modell.istEntwuerfe)
                }
                .buttonStyle(.plain)
                // Der Punkt steht links im Rand, der Kreis dort, wo sonst der Text begänne.
                .listRowInsets(EdgeInsets(top: 6, leading: 6, bottom: 6, trailing: 16))
                .durchsichtigeZeile(farben.grund)
                .listRowSeparatorTint(farben.linie)
                .swipeActions(edge: .leading, allowsFullSwipe: true) {
                    if !modell.istEntwuerfe {
                        Button("Archivieren", systemImage: "archivebox") {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .archiv) }
                        }
                        .tint(farben.archivieren)
                    }
                }
                .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                    if modell.istEntwuerfe {
                        Button("Verwerfen", systemImage: "trash", role: .destructive) {
                            Task { await modell.entwuerfeVerwerfen([zeile.threadId]) }
                        }
                    } else {
                        Button("Löschen", systemImage: "trash", role: .destructive) {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .papierkorb) }
                        }
                    }
                }
                .contextMenu {
                    if !modell.istEntwuerfe {
                        Menu("Schlummern", systemImage: "alarm") {
                            SchlummerKnoepfe { bis in
                                Task { await modell.schlummern([zeile.threadId], bis: bis) }
                            } datumWaehlen: {
                                schlummerTagFuer = [zeile.threadId]
                            }
                        }
                        Menu("Verschieben nach", systemImage: "folder") {
                            ForEach(verschiebeziele, id: \.id) { ziel in
                                Button(ziel.beschriftung) {
                                    Task { await modell.verschieben([zeile.threadId], nachOrdnerId: ziel.id) }
                                }
                            }
                        }
                        Button("Archivieren", systemImage: "archivebox") {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .archiv) }
                        }
                    }
                }
                .onAppear {
                    if zeile.threadId == modell.zeilen.last?.threadId {
                        Task { await modell.mehr() }
                    }
                }
            }
        }
        .listStyle(.plain)
        // Eine andere Wahl beginnt oben, wie weit auch gerollt war.
        .id(modell.gezeigterStand)
        .schemagrund(farben.grund)
        .safeAreaInset(edge: .top, spacing: 0) {
            if leisteOffen {
                Filterleiste(modell: modell)
            }
        }
        .overlay {
            if modell.laedt, modell.zeilen.isEmpty {
                ProgressView()
            } else if modell.zeilen.isEmpty {
                ContentUnavailableView(leerHinweis(filter: modell.filter, ordner: modell.gewaehlterOrdner?.beschriftung), systemImage: symbol(modell.gewaehlterOrdner?.rolle ?? .eingang))
            }
        }
        .refreshable { await modell.aktualisieren() }
        .navigationTitle(modell.gewaehlterOrdner?.beschriftung ?? "Postfach")
        // Der grosse Titel läge unter der Filterleiste.
        .navigationBarTitleDisplayMode(leisteOffen ? .inline : .automatic)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button("Ordner", systemImage: "sidebar.left") { ordnerOffen = true }
                    .accessibilityIdentifier("ordnerWahl")
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                if modell.listeWaehlbar {
                    Listenmenue(modell: modell)
                }
                Button("Suchen", systemImage: "magnifyingglass") {
                    if let kontoId = modell.kontoId { app.oeffnen(.suche(kontoId: kontoId)) }
                }
                .accessibilityIdentifier("suchen")
                Button("Einstellungen", systemImage: "gearshape") { app.oeffnen(.einstellungen) }
                    .accessibilityIdentifier("einstellungen")
            }
            ToolbarItem(placement: .status) {
                Text(modell.gleichtAb ? "Wird abgeglichen …" : (modell.gewaehltesKonto?.adresse ?? ""))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            ToolbarItem(placement: .bottomBar) {
                Button("Schreiben", systemImage: "square.and.pencil") {
                    if let kontoId = modell.kontoId {
                        app.schreiben = .vorlage(kontoId: kontoId, art: .neu, bezugNachrichtId: nil)
                    }
                }
                .accessibilityIdentifier("schreiben")
            }
        }
        .sheet(isPresented: $ordnerOffen) {
            OrdnerBlatt(modell: modell) { app.oeffnen(.einrichten) }
        }
        .sheet(isPresented: Binding(get: { schlummerTagFuer != nil }, set: { if !$0 { schlummerTagFuer = nil } })) {
            SchlummerBlatt { bis in
                let ids = schlummerTagFuer ?? []
                Task { await modell.schlummern(ids, bis: bis) }
            }
        }
        .task {
            // Das erste Erscheinen lädt; jedes weitere (zurück aus einem
            // Gespräch, den Einstellungen) zieht Gelesenes und Geändertes nach.
            if erschienen {
                await modell.neuLesen()
            } else {
                erschienen = true
                await modell.laden()
            }
        }
        .task { await modell.hoeren(umgebung.ereignisse.strom()) }
        .onChange(of: umgebung.leiste.bestand) {
            Task { await modell.neuLesen() }
        }
        .onChange(of: app.schreiben) { _, neu in
            if neu == nil { Task { await modell.neuLesen() } }
        }
        .onChange(of: modell.meldung) { _, meldung in
            if let meldung {
                umgebung.leiste.zeigen(meldung)
                modell.meldung = nil
            }
        }
    }

    private var leisteOffen: Bool { modell.listeWaehlbar && !modell.listeInVorgabe }

    private var verschiebeziele: [OrdnerAnsicht] {
        modell.ordner.filter { $0.id != modell.ordnerId && $0.rolle != .entwuerfe }
    }

    private var kontoHinweis: String? {
        switch modell.gewaehltesKonto?.gesundheit {
        case let .kaputt(grund): "Keine Verbindung: \(grund)"
        case let .anmeldungNoetig(grund): "Neu anmelden: \(grund)"
        case let .wacklig(grund): "Verbindung wacklig: \(grund)"
        default: nil
        }
    }

    private func oeffnen(_ zeile: ThreadZeile) {
        guard let ordnerId = modell.ordnerId else { return }
        if modell.istEntwuerfe {
            app.schreiben = .entwurf(ordnerId: ordnerId, schluessel: zeile.threadId)
        } else {
            app.oeffnen(.gespraech(ordnerId: ordnerId, threadId: zeile.threadId, betreff: zeile.betreff, markiert: zeile.markiert))
        }
    }
}
