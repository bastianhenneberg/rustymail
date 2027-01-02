import SwiftUI
@preconcurrency import RustyMailKern

/// Die Gesprächsliste eines Ordners. Wischen nach rechts archiviert, nach
/// links löscht; beides mit Rückgängig in der Leiste. In „Entwürfe“ verwirft
/// Wischen nach links, erst nach einer Rückfrage. Langer Druck: Antworten,
/// Weiterleiten, gelesen/ungelesen, Markieren, Schlummern, Verschieben,
/// Archivieren und Löschen. „Auswählen“ oder ein Tipp auf den Absenderkreis
/// nimmt mehrere auf einmal.
struct PostfachBildschirm: View {
    @Environment(AppModell.self) private var app
    let umgebung: Umgebung
    @State private var modell: PostfachModell
    @State private var ordnerOffen = false
    @State private var schlummerTagFuer: [String]?
    /// The draft the question is about, by the key of its row (#12070).
    @State private var draftToDiscard: String?
    @State private var erschienen = false
    @State private var selection = RowSelection()
    @State private var anchor = ListAnchor()

    @Environment(\.farben) private var farben

    init(umgebung: Umgebung) {
        self.umgebung = umgebung
        _modell = State(initialValue: PostfachModell(
            quelle: umgebung.quelle,
            zeigen: { kontoId, ordnerId in umgebung.wache.ordnerZeigen(kontoId: kontoId, ordnerId: ordnerId) },
            melden: { umgebung.leiste.zeigen($0) },
            area: umgebung.areaFilter.filter,
            rememberArea: { umgebung.areaFilter.set($0) }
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
                    if editing { toggle(zeile) } else { oeffnen(zeile) }
                } label: {
                    Zeile(zeile: zeile, entwurf: modell.istEntwuerfe, chosen: chosen(zeile))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(chosen(zeile) ? .isSelected : [])
                .overlay(alignment: .topLeading) {
                    // While choosing, the whole row does what the circle does.
                    if !editing, !modell.istEntwuerfe {
                        CircleButton(name: beteiligteLesbar(zeile, entwurf: false)) { toggle(zeile) }
                    }
                }
                // Der Punkt steht links im Rand, der Kreis dort, wo sonst der Text begänne.
                .listRowInsets(EdgeInsets(top: 6, leading: 6, bottom: 6, trailing: 16))
                .listenzeile(farben, chosen: chosen(zeile))
                .listRowSeparatorTint(farben.linie)
                .swipeActions(edge: .leading, allowsFullSwipe: true) {
                    if !modell.istEntwuerfe, !editing {
                        Button(T.archive, systemImage: "archivebox") {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .archiv) }
                        }
                        .tint(farben.archivieren)
                        readButton(zeile)
                    }
                }
                .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                    if editing {
                        // No swiping while choosing.
                    } else if modell.istEntwuerfe {
                        // Not `.destructive`: That takes the row away before the question is answered.
                        Button(T.discard, systemImage: "trash") { draftToDiscard = zeile.threadId }
                            .tint(.red)
                    } else {
                        Button(T.delete, systemImage: "trash", role: .destructive) {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .papierkorb) }
                        }
                        flagButton(zeile)
                    }
                }
                .contextMenu {
                    if !modell.istEntwuerfe {
                        Section {
                            replyButton(T.reply, "arrowshape.turn.up.left", .reply, zeile)
                            replyButton(T.replyAll, "arrowshape.turn.up.left.2", .replyAll, zeile)
                            replyButton(T.forward, "arrowshape.turn.up.right", .forward, zeile)
                        }
                        Section {
                            readButton(zeile)
                            flagButton(zeile)
                        }
                        Menu(T.snooze, systemImage: "alarm") {
                            SchlummerKnoepfe { bis in
                                Task { await modell.schlummern([zeile.threadId], bis: bis) }
                            } datumWaehlen: {
                                schlummerTagFuer = [zeile.threadId]
                            }
                        }
                        Menu(T.moveTo, systemImage: "folder") {
                            ForEach(moveTargets) { ziel in
                                Button(ziel.path) {
                                    Task { await modell.verschieben([zeile.threadId], nachOrdnerId: ziel.id) }
                                }
                            }
                        }
                        Button(T.archive, systemImage: "archivebox") {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .archiv) }
                        }
                        if let spam = modell.spamFolder {
                            Button(T.markSpam, systemImage: "xmark.bin") {
                                Task { await modell.verschieben([zeile.threadId], nachOrdnerId: spam.id) }
                            }
                        }
                        Button(T.delete, systemImage: "trash", role: .destructive) {
                            Task { await modell.wegraeumen([zeile.threadId], nach: .papierkorb) }
                        }
                    }
                }
            }
            Listenabschluss(modell: modell)
        }
        .listStyle(.plain)
        .background(ListAnchorProbe(anchor: anchor))
        // Eine andere Wahl beginnt oben, wie weit auch gerollt war.
        .id(modell.gezeigterStand)
        .schemagrund(farben.grund)
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                if leisteOffen {
                    Filterleiste(modell: modell)
                }
                if modell.trashBarVisible, !editing {
                    TrashBar(modell: modell) { contents in
                        umgebung.leiste.forgetUndo(from: contents.folderId)
                        Task { await modell.confirmEmptyTrash(contents) }
                    }
                }
            }
        }
        .overlay {
            if modell.laedt, modell.zeilen.isEmpty {
                ProgressView()
            } else if modell.noAccountInArea {
                ContentUnavailableView(T.noAccountInArea, systemImage: "person.crop.circle")
            } else if modell.zeilen.isEmpty, modell.listenende == nil {
                ContentUnavailableView(leerHinweis(filter: modell.filter, ordner: modell.gewaehlterOrdner?.label), systemImage: symbol(modell.gewaehlterOrdner?.role ?? .inbox))
            }
        }
        .refreshable { await modell.aktualisieren() }
        .navigationTitle(editing ? selectionTitle(selection.ids.count) : (modell.gewaehlterOrdner?.label ?? T.mailboxTitle))
        // Der grosse Titel läge unter der Filterleiste.
        .navigationBarTitleDisplayMode(leisteOffen || modell.trashBarVisible || editing ? .inline : .automatic)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Button(T.folders, systemImage: "sidebar.left") { ordnerOffen = true }
                    .accessibilityIdentifier("ordnerWahl")
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                if editing {
                    Button(allSelected ? T.selectNone : T.selectAll) {
                        selection.ids = allSelected ? [] : Set(modell.zeilen.map(\.threadId))
                    }
                    .accessibilityIdentifier("alleWaehlen")
                    Button(T.done) { endSelecting() }
                        .fontWeight(.semibold)
                        .accessibilityIdentifier("auswahlFertig")
                } else {
                    if modell.listeWaehlbar {
                        Listenmenue(modell: modell)
                    }
                    Button(T.searchAction, systemImage: "magnifyingglass") {
                        if let kontoId = modell.kontoId { app.oeffnen(.suche(kontoId: kontoId)) }
                    }
                    .disabled(modell.kontoId == nil)
                    .accessibilityIdentifier("suchen")
                    if !modell.istEntwuerfe, !modell.zeilen.isEmpty {
                        Button(T.select, systemImage: "checkmark.circle") {
                            holdPlace()
                            withAnimation { selection.active = true }
                        }
                        .accessibilityIdentifier("auswaehlen")
                    }
                    Button(T.settings, systemImage: "gearshape") { app.oeffnen(.einstellungen) }
                        .accessibilityIdentifier("einstellungen")
                }
            }
            ToolbarItem(placement: .status) {
                if !editing {
                    Text(modell.gleichtAb ? T.syncing : (modell.gewaehltesKonto?.address ?? ""))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            ToolbarItemGroup(placement: .bottomBar) {
                if editing {
                    SelectionBar(
                        count: selection.ids.count,
                        targets: moveTargets,
                        spam: modell.spamFolder,
                        anyUnread: modell.zeilen.contains { selection.ids.contains($0.threadId) && $0.unread },
                        anyUnflagged: modell.zeilen.contains { selection.ids.contains($0.threadId) && !$0.flagged },
                        act: actOnSelection,
                        pickDay: { schlummerTagFuer = Array(selection.ids) }
                    )
                } else {
                    Button(T.compose, systemImage: "square.and.pencil") {
                        if let kontoId = modell.kontoId {
                            app.schreiben = .vorlage(kontoId: kontoId, art: .new, bezugNachrichtId: nil)
                        }
                    }
                    .disabled(modell.kontoId == nil)
                    .accessibilityIdentifier("schreiben")
                }
            }
        }
        .alert(
            T.draftDiscardQuestion,
            isPresented: Binding(get: { draftToDiscard != nil }, set: { if !$0 { draftToDiscard = nil } }),
            presenting: draftToDiscard
        ) { key in
            Button(T.discard, role: .destructive) {
                Task { await modell.entwuerfeVerwerfen([key]) }
            }
            Button(T.cancel, role: .cancel) {}
        } message: { _ in
            Text(T.discardedDraftsAreGone)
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
            modell.rowsWillChange = { [anchor] in anchor.willChange(from: $0, to: $1) }
            if erschienen {
                await modell.neuLesen()
            } else {
                erschienen = true
                await modell.laden()
            }
        }
        .task { await modell.hoeren(umgebung.ereignisse.strom()) }
        .onChange(of: kontoHinweis == nil, initial: true) { _, none in anchor.section = none ? 0 : 1 }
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
        .onChange(of: modell.emptyTrash.message) { _, message in
            if let message {
                umgebung.leiste.zeigen(message)
                modell.emptyTrash.message = nil
            }
        }
        .onChange(of: modell.refusal) { _, refusal in
            if let refusal {
                umgebung.leiste.show(refusal.text, refused: refusal.refused)
                modell.refusal = nil
            }
        }
    }

    private var editing: Bool { selection.active }

    private func chosen(_ zeile: ThreadSummary) -> Bool { selection.ids.contains(zeile.threadId) }

    private var allSelected: Bool { !modell.zeilen.isEmpty && selection.ids.count == modell.zeilen.count }

    /// Choosing builds every row anew; the list stays where it is.
    private func holdPlace() {
        let rows = modell.zeilen.map(\.threadId)
        anchor.willChange(from: rows, to: rows)
    }

    private func endSelecting() {
        holdPlace()
        withAnimation { selection = RowSelection() }
    }

    /// A tap on the circle, or on any part of the row while choosing.
    private func toggle(_ zeile: ThreadSummary) {
        holdPlace()
        withAnimation { selection.toggle(zeile.threadId) }
    }

    /// One action on all chosen conversations; afterwards the list is out of selecting.
    private func actOnSelection(_ action: SelectionAction) {
        let ids = modell.zeilen.map(\.threadId).filter(selection.ids.contains)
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

    private func readButton(_ zeile: ThreadSummary) -> some View {
        Button(
            zeile.unread ? T.markRead : T.markUnread,
            systemImage: zeile.unread ? "envelope.open" : "envelope.badge"
        ) {
            Task { await modell.markRead([zeile.threadId], read: zeile.unread) }
        }
        .tint(farben.verweis ?? Color(uiColor: .systemBlue))
    }

    private func flagButton(_ zeile: ThreadSummary) -> some View {
        Button(zeile.flagged ? T.unflag : T.flag, systemImage: zeile.flagged ? "star.slash" : "star") {
            Task { await modell.flag([zeile.threadId], flagged: !zeile.flagged) }
        }
        .tint(farben.stern)
    }

    private func replyButton(_ title: String, _ symbol: String, _ art: ComposeKind, _ zeile: ThreadSummary) -> some View {
        Button(title, systemImage: symbol) {
            Task {
                guard let kontoId = modell.kontoId, let target = await modell.replyTarget(zeile.threadId) else { return }
                app.schreiben = .vorlage(kontoId: kontoId, art: art, bezugNachrichtId: target)
            }
        }
    }

    private var leisteOffen: Bool { modell.listeWaehlbar && !modell.listeInVorgabe }

    private var moveTargets: [FilingPlace] { filingPlaces(modell.ordner, from: modell.ordnerId) }

    private var kontoHinweis: String? {
        switch modell.gewaehltesKonto?.health {
        case let .broken(grund): T.noConnection(grund)
        case let .loginRequired(grund): T.reloginReason(grund)
        case let .degraded(grund): T.connectionShaky(grund)
        default: nil
        }
    }

    private func oeffnen(_ zeile: ThreadSummary) {
        guard let ordnerId = modell.ordnerId, !editing else { return }
        if modell.istEntwuerfe {
            app.schreiben = .entwurf(ordnerId: ordnerId, schluessel: zeile.threadId)
        } else {
            app.oeffnen(.gespraech(ordnerId: ordnerId, threadId: zeile.threadId, betreff: zeile.subject, markiert: zeile.flagged))
        }
    }
}
