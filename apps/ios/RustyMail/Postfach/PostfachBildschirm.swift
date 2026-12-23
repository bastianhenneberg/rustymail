import SwiftUI
@preconcurrency import RustyMailKern

/// Die Gesprächsliste eines Ordners. Wischen nach rechts archiviert, nach
/// links löscht (in „Entwürfe“: verwirft); beides mit Rückgängig in der
/// Leiste. Langer Druck: Antworten, Weiterleiten, gelesen/ungelesen,
/// Markieren, Schlummern und Verschieben. „Auswählen“ nimmt mehrere auf einmal.
struct PostfachBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @State private var modell: PostfachModell
    @State private var ordnerOffen = false
    @State private var schlummerTagFuer: [String]?
    @State private var erschienen = false
    @State private var editMode: EditMode = .inactive
    @State private var selection: Set<String> = []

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
        List(selection: $selection) {
            if let hinweis = kontoHinweis {
                Section {
                    Label(hinweis, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(farben.warnung)
                        .font(.footnote)
                }
            }
            ForEach(modell.zeilen, id: \.threadId) { zeile in
                Group {
                    // While choosing, the row is no button: a button takes the tap
                    // the list needs to choose it.
                    if editing {
                        Zeile(zeile: zeile, entwurf: modell.istEntwuerfe)
                    } else {
                        Button {
                            oeffnen(zeile)
                        } label: {
                            Zeile(zeile: zeile, entwurf: modell.istEntwuerfe)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .tag(zeile.threadId)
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
                        readButton(zeile)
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
                        flagButton(zeile)
                    }
                }
                .contextMenu {
                    if !modell.istEntwuerfe {
                        Section {
                            replyButton("Antworten", "arrowshape.turn.up.left", .antworten, zeile)
                            replyButton("Allen antworten", "arrowshape.turn.up.left.2", .allenAntworten, zeile)
                            replyButton("Weiterleiten", "arrowshape.turn.up.right", .weiterleiten, zeile)
                        }
                        Section {
                            readButton(zeile)
                            flagButton(zeile)
                        }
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
                        if let spam = modell.spamFolder {
                            Button("Als Spam", systemImage: "xmark.bin") {
                                Task { await modell.verschieben([zeile.threadId], nachOrdnerId: spam.id) }
                            }
                        }
                    }
                }
            }
            Listenabschluss(modell: modell)
        }
        .listStyle(.plain)
        .environment(\.editMode, $editMode)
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
            } else if modell.zeilen.isEmpty, modell.listenende == nil {
                ContentUnavailableView(leerHinweis(filter: modell.filter, ordner: modell.gewaehlterOrdner?.beschriftung), systemImage: symbol(modell.gewaehlterOrdner?.rolle ?? .eingang))
            }
        }
        .refreshable { await modell.aktualisieren() }
        .navigationTitle(editing ? selectionTitle(selection.count) : (modell.gewaehlterOrdner?.beschriftung ?? "Postfach"))
        // Der grosse Titel läge unter der Filterleiste.
        .navigationBarTitleDisplayMode(leisteOffen || editing ? .inline : .automatic)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button("Ordner", systemImage: "sidebar.left") { ordnerOffen = true }
                    .accessibilityIdentifier("ordnerWahl")
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                if editing {
                    Button(allSelected ? "Keine auswählen" : "Alle auswählen") {
                        selection = allSelected ? [] : Set(modell.zeilen.map(\.threadId))
                    }
                    .accessibilityIdentifier("alleWaehlen")
                    Button("Fertig") { endSelecting() }
                        .fontWeight(.semibold)
                        .accessibilityIdentifier("auswahlFertig")
                } else {
                    if modell.listeWaehlbar {
                        Listenmenue(modell: modell)
                    }
                    Button("Suchen", systemImage: "magnifyingglass") {
                        if let kontoId = modell.kontoId { app.oeffnen(.suche(kontoId: kontoId)) }
                    }
                    .accessibilityIdentifier("suchen")
                    if !modell.istEntwuerfe, !modell.zeilen.isEmpty {
                        Button("Auswählen", systemImage: "checkmark.circle") {
                            withAnimation { editMode = .active }
                        }
                        .accessibilityIdentifier("auswaehlen")
                    }
                    Button("Einstellungen", systemImage: "gearshape") { app.oeffnen(.einstellungen) }
                        .accessibilityIdentifier("einstellungen")
                }
            }
            ToolbarItem(placement: .status) {
                if !editing {
                    Text(modell.gleichtAb ? "Wird abgeglichen …" : (modell.gewaehltesKonto?.adresse ?? ""))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            ToolbarItemGroup(placement: .bottomBar) {
                if editing {
                    SelectionBar(
                        count: selection.count,
                        targets: verschiebeziele,
                        spam: modell.spamFolder,
                        anyUnread: modell.zeilen.contains { selection.contains($0.threadId) && $0.ungelesen },
                        anyUnflagged: modell.zeilen.contains { selection.contains($0.threadId) && !$0.markiert },
                        act: actOnSelection,
                        pickDay: { schlummerTagFuer = Array(selection) }
                    )
                } else {
                    Button("Schreiben", systemImage: "square.and.pencil") {
                        if let kontoId = modell.kontoId {
                            app.schreiben = .vorlage(kontoId: kontoId, art: .neu, bezugNachrichtId: nil)
                        }
                    }
                    .accessibilityIdentifier("schreiben")
                }
            }
        }
        .sheet(isPresented: $ordnerOffen) {
            OrdnerBlatt(modell: modell) { app.oeffnen(.einrichten) }
        }
        .sheet(isPresented: Binding(get: { schlummerTagFuer != nil }, set: { if !$0 { schlummerTagFuer = nil } })) {
            SchlummerBlatt { bis in
                let ids = schlummerTagFuer ?? []
                endSelecting()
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

    private var editing: Bool { editMode.isEditing }

    private var allSelected: Bool { !modell.zeilen.isEmpty && selection.count == modell.zeilen.count }

    private func endSelecting() {
        withAnimation { editMode = .inactive }
        selection = []
    }

    /// One action on all chosen conversations; afterwards the list is out of selecting.
    private func actOnSelection(_ action: SelectionAction) {
        let ids = modell.zeilen.map(\.threadId).filter(selection.contains)
        endSelecting()
        Task {
            switch action {
            case .archive: await modell.wegraeumen(ids, nach: .archiv)
            case .delete: await modell.wegraeumen(ids, nach: .papierkorb)
            case let .move(target): await modell.verschieben(ids, nachOrdnerId: target)
            case let .snooze(until): await modell.schlummern(ids, bis: until)
            case let .read(read): await modell.markRead(ids, read: read)
            case let .flag(flagged): await modell.flag(ids, flagged: flagged)
            }
        }
    }

    private func readButton(_ zeile: ThreadZeile) -> some View {
        Button(
            zeile.ungelesen ? "Als gelesen markieren" : "Als ungelesen markieren",
            systemImage: zeile.ungelesen ? "envelope.open" : "envelope.badge"
        ) {
            Task { await modell.markRead([zeile.threadId], read: zeile.ungelesen) }
        }
        .tint(farben.verweis ?? Color(uiColor: .systemBlue))
    }

    private func flagButton(_ zeile: ThreadZeile) -> some View {
        Button(zeile.markiert ? "Markierung entfernen" : "Markieren", systemImage: zeile.markiert ? "star.slash" : "star") {
            Task { await modell.flag([zeile.threadId], flagged: !zeile.markiert) }
        }
        .tint(farben.stern)
    }

    private func replyButton(_ title: String, _ symbol: String, _ art: Schreibart, _ zeile: ThreadZeile) -> some View {
        Button(title, systemImage: symbol) {
            Task {
                guard let kontoId = modell.kontoId, let target = await modell.replyTarget(zeile.threadId) else { return }
                app.schreiben = .vorlage(kontoId: kontoId, art: art, bezugNachrichtId: target)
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
        guard let ordnerId = modell.ordnerId, !editing else { return }
        if modell.istEntwuerfe {
            app.schreiben = .entwurf(ordnerId: ordnerId, schluessel: zeile.threadId)
        } else {
            app.oeffnen(.gespraech(ordnerId: ordnerId, threadId: zeile.threadId, betreff: zeile.betreff, markiert: zeile.markiert))
        }
    }
}
