import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Ein Gespräch als Stapel auf einer Zeitleiste (#11760), in der Reihenfolge
/// aus den Einstellungen: Neues offen, Bekanntes eine Zeile. HTML steht sofort
/// im Original da. Beim Öffnen rollt es zur ersten ungelesenen, sonst zur neuesten.
struct GespraechBildschirm: View {
    @Environment(AppModell.self) private var app
    @Environment(\.openURL) private var oeffnen
    let umgebung: Umgebung
    let betreff: String
    @State private var modell: GespraechModell
    @State private var schlummerTag = false
    @State private var verweis: URL?
    @State private var bilder: Mailbilder
    @Environment(\.farben) private var farben
    @State private var sperre = Sperre.laedt
    /// Where the view stands; set once when the conversation has arrived.
    @State private var position = ScrollPosition(idType: String.self)
    @State private var jumped = false
    /// Where the conversation opened, as long as the reader has not scrolled
    /// themselves: the original gets its height only after the first layout, and
    /// the jump is repeated then, or the view would stay at the top.
    @State private var jumpTarget: String?
    @State private var summary: SummaryModel

    init(umgebung: Umgebung, ordnerId: String, threadId: String, betreff: String, markiert: Bool) {
        self.umgebung = umgebung
        self.betreff = betreff
        _bilder = State(initialValue: Mailbilder(quelle: umgebung.quelle))
        _summary = State(initialValue: SummaryModel(quelle: umgebung.quelle, ordnerId: ordnerId, threadId: threadId))
        _modell = State(initialValue: GespraechModell(
            quelle: umgebung.quelle,
            ordnerId: ordnerId,
            threadId: threadId,
            markiert: markiert,
            melden: { umgebung.leiste.zeigen($0) }
        ))
    }

    var body: some View {
        let entries = timeline(modell.nachrichten, modell.stapel, order: umgebung.reading.order)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Text(betreff.isEmpty ? T.subjectMissing : betreff)
                    .font(.title3.bold())
                    .foregroundStyle(farben.text)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 4)
                    .accessibilityIdentifier("betreff")
                SummaryCard(model: summary) { app.oeffnen(.assistant) }
                    .id("summary")
                suggestionCards
                ForEach(entries) { entry in
                    let above = entry.id != entries.first?.id
                    let below = entry.id != entries.last?.id
                    switch entry {
                    case let .day(ms):
                        DayRow(ms: ms, above: above, below: below)
                    case let .entry(.buendel(anzahl)):
                        Buendelzeile(anzahl: anzahl, above: above, below: below) { umklappen { $0.buendelOffen = true } }
                    case let .entry(.zu(nachricht, bezug)):
                        Zugeklappt(nachricht: nachricht, bezug: bezug, above: above, below: below) {
                            umklappen { $0.offen.umschalten(nachricht.id) }
                        }
                    case let .entry(.offen(nachricht, bezug)):
                        offen(nachricht, bezug: bezug, above: above, below: below)
                    }
                }
            }
            .scrollTargetLayout()
        }
        .scrollPosition($position, anchor: .top)
        // Room under the last line, so the end of the mail stays readable above
        // the floating buttons of the bottom bar.
        .contentMargins(.bottom, 24, for: .scrollContent)
        .onChange(of: modell.laedt) { _, laedt in
            // Once: afterwards the reader decides where to stand.
            let shown = timeline(modell.nachrichten, modell.stapel, order: umgebung.reading.order)
            guard !laedt, !jumped, let target = scrollTarget(modell.nachrichten, shown) else { return }
            jumped = true
            // A suggestion that waits here stands at the top and is not rolled past.
            guard umgebung.suggestions.shown[place] == nil else { return }
            jumpTarget = target
            position.scrollTo(id: target, anchor: .top)
        }
        .onScrollGeometryChange(for: CGFloat.self, of: { $0.contentSize.height }) { _, _ in
            guard let jumpTarget else { return }
            position.scrollTo(id: jumpTarget, anchor: .top)
        }
        .onScrollPhaseChange { _, phase in
            // From the first touch on, the reader decides where to stand.
            if phase == .interacting { jumpTarget = nil }
        }
        .background(farben.grund ?? .clear)
        .overlay {
            if modell.laedt { ProgressView() }
        }
        // Verweise im Text öffnen erst nach Rückfrage.
        .environment(\.openURL, OpenURLAction { adresse in
            verweis = adresse
            return .handled
        })
        .confirmationDialog(
            T.openLinkQuestion,
            isPresented: Binding(get: { verweis != nil }, set: { if !$0 { verweis = nil } }),
            presenting: verweis
        ) { adresse in
            Button(T.openInBrowser) { oeffnen(adresse) }
        } message: { adresse in
            Text(adresse.absoluteString)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if summary.available {
                    assistantMenu
                }
                Button(modell.markiert ? T.unflag : T.flag, systemImage: modell.markiert ? "star.fill" : "star") {
                    Task { await modell.markieren() }
                }
                Menu(T.more, systemImage: "ellipsis.circle") {
                    Button(T.markUnread, systemImage: "envelope.badge") {
                        Task { await modell.ungelesen() }
                    }
                    Menu(T.snooze, systemImage: "alarm") {
                        SchlummerKnoepfe { bis in
                            Task { await modell.schlummern(bis: bis) }
                        } datumWaehlen: {
                            schlummerTag = true
                        }
                    }
                    Menu(T.moveTo, systemImage: "folder") {
                        ForEach(modell.ordner, id: \.id) { ziel in
                            Button(ziel.label) {
                                Task { await modell.verschieben(nachOrdnerId: ziel.id) }
                            }
                        }
                    }
                    // The core finds the spam folder, by role or by name.
                    if let spam = folderForRole(folders: modell.ordner, role: .spam) {
                        Button(T.markSpam, systemImage: "xmark.bin") {
                            Task { await modell.verschieben(nachOrdnerId: spam.id) }
                        }
                    }
                }
                .accessibilityIdentifier("mehr")
            }
            ToolbarItemGroup(placement: .bottomBar) {
                Button(T.archive, systemImage: "archivebox") {
                    Task { await modell.archivieren() }
                }
                Spacer()
                Button(T.delete, systemImage: "trash") {
                    Task { await modell.loeschen() }
                }
                Spacer()
                Button(T.reply, systemImage: "arrowshape.turn.up.left") {
                    // Wie unter Android: Antworten meint die letzte offene Nachricht.
                    if let ziel = antwortziel(modell.nachrichten, modell.stapel) {
                        app.schreiben = .vorlage(kontoId: modell.kontoId, art: .reply, bezugNachrichtId: ziel.id)
                    }
                }
                .accessibilityIdentifier("antworten")
            }
        }
        .sheet(isPresented: $schlummerTag) {
            SchlummerBlatt { bis in
                Task { await modell.schlummern(bis: bis) }
            }
        }
        .onAppear { inFront(app.schreiben == nil) }
        .onDisappear { inFront(false) }
        .task { await modell.laden() }
        .task { await modell.hoeren(umgebung.ereignisse.strom()) }
        // Again on every return, e.g. from the assistant's settings.
        .task { await summary.load() }
        // Which senders may load images at once; again when messages come in.
        .task(id: modell.nachrichten.map(\.id)) { await bilder.refresh(modell.nachrichten.map(\.id)) }
        .onChange(of: app.schreiben) { _, neu in
            // Zurück aus der Schreibmaske: die eben gesendete Antwort aus
            // „Gesendet“ holen; das Ereignis des Abgleichs zieht sie nach.
            inFront(neu == nil)
            if neu == nil { Task { await umgebung.gesendet.holen(modell.kontoId) } }
        }
        .task { sperre = await Sperrliste.holen().map(Sperre.da) ?? .fehlt }
        .onChange(of: modell.weg) { _, weg in
            if weg { app.zurueck() }
        }
        .onChange(of: modell.meldung) { _, meldung in
            if let meldung {
                umgebung.leiste.zeigen(meldung)
                modell.meldung = nil
            }
        }
    }

    private var place: ConversationPlace {
        ConversationPlace(folderId: modell.ordnerId, threadId: modell.threadId)
    }

    @ViewBuilder
    private var suggestionCards: some View {
        let shown = umgebung.suggestions.shown[place]
        if let reply = shown?.reply {
            ReplyCard(
                reply: reply,
                open: { umgebung.suggestions.openReply(place, toAnswer: messageToAnswer(modell.nachrichten)?.id, open: openSuggested) },
                openSettings: { app.oeffnen(.assistant) },
                close: { umgebung.suggestions.closeReply(place) }
            )
        }
        if let folder = shown?.folder {
            FolderCard(
                folder: folder,
                move: moveToSuggested,
                openSettings: { app.oeffnen(.assistant) },
                close: { umgebung.suggestions.closeFolder(place) }
            )
        }
    }

    /// Asked the assistant: up to where the answer appears.
    private func toTop() {
        jumpTarget = nil
        withAnimation { position.scrollTo(edge: .top) }
    }

    private var assistantMenu: some View {
        Menu(T.assistant, systemImage: "sparkles") {
            Button(T.summarize, systemImage: "text.alignleft") {
                toTop()
                Task { await summary.summarize() }
            }
            .disabled(summary.running || modell.nachrichten.isEmpty)
            .accessibilityIdentifier("zusammenfassen")
            let answered = messageToAnswer(modell.nachrichten)?.id
            Button {
                guard let answered else { return }
                toTop()
                umgebung.suggestions.suggestReply(place, answered: answered, open: openSuggested)
            } label: {
                Label(T.suggestReply, systemImage: "arrowshape.turn.up.left")
                if answered == nil, !modell.nachrichten.isEmpty { Text(T.noMessageToAnswer) }
            }
            .disabled(answered == nil)
            .accessibilityIdentifier("antwortVorschlagen")
            Button(T.suggestFolder, systemImage: "folder") {
                toTop()
                umgebung.suggestions.suggestFolder(place)
            }
            .disabled(modell.nachrichten.isEmpty)
            .accessibilityIdentifier("ordnerVorschlagen")
        }
        .accessibilityIdentifier("assistentMenue")
    }

    /// Always „Antworten“; it opens as a draft and is sent only by the person.
    private func openSuggested(_ reply: SuggestedReply) {
        app.schreiben = .vorlage(kontoId: modell.kontoId, art: .reply, bezugNachrichtId: reply.answered, suggested: reply)
    }

    /// The tap on „Verschieben nach …“, the only way from a suggestion to a move.
    private func moveToSuggested(_ folderId: String, _ name: String) {
        Task {
            await modell.verschieben(nachOrdnerId: folderId, name: name)
            if modell.weg { umgebung.suggestions.closeFolder(place) }
        }
    }

    /// In front only while no compose form lies above it.
    private func inFront(_ yes: Bool) {
        guard yes else { return umgebung.suggestions.leave(place) }
        umgebung.suggestions.enter(place) { [modell = modell] in messageToAnswer(modell.nachrichten)?.id }
    }

    private func offen(_ nachricht: MessageInfo, bezug: String?, above: Bool, below: Bool) -> some View {
        Nachrichtenkarte(
            nachricht: nachricht,
            bezug: bezug,
            koerper: sichtbar(nachricht, modell.fassungen[nachricht.id], modell.stapel),
            stapel: modell.stapel,
            umklappen: umklappen,
            zuklappen: modell.nachrichten.count > 1 ? { umklappen { $0.offen.umschalten(nachricht.id) } } : nil,
            bilder: bilder,
            sperre: sperre,
            schreiben: { art in
                app.schreiben = .vorlage(kontoId: modell.kontoId, art: art, bezugNachrichtId: nachricht.id)
            },
            verweis: { verweis = $0 },
            above: above,
            below: below,
            font: umgebung.reading.font,
            quelle: umgebung.quelle
        )
    }

    private func umklappen(_ schritt: @escaping (inout Stapel) -> Void) {
        jumpTarget = nil
        Task { await modell.umklappen(schritt) }
    }
}

/// Die Regelliste der WebViews: Ohne sie steht HTML schlicht da, nie ungesperrt.
enum Sperre {
    case laedt, fehlt
    case da(WKContentRuleList)
}
