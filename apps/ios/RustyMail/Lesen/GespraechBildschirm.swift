import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Ein Gespräch, älteste Nachricht zuerst. HTML steht sofort im Original da.
struct GespraechBildschirm: View {
    @Environment(AppModell.self) private var app
    @Environment(\.openURL) private var oeffnen
    let umgebung: Umgebung
    let betreff: String
    @State private var modell: GespraechModell
    @State private var schlummerTag = false
    @State private var verweis: URL?
    @State private var bilder: Mailbilder
    @State private var sperre = Sperre.laedt

    init(umgebung: Umgebung, ordnerId: String, threadId: String, betreff: String, markiert: Bool) {
        self.umgebung = umgebung
        self.betreff = betreff
        _bilder = State(initialValue: Mailbilder(quelle: umgebung.quelle))
        _modell = State(initialValue: GespraechModell(
            quelle: umgebung.quelle,
            ordnerId: ordnerId,
            threadId: threadId,
            markiert: markiert,
            melden: { umgebung.leiste.zeigen($0) }
        ))
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Text(betreff.isEmpty ? "(ohne Betreff)" : betreff)
                    .font(.title3.bold())
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
                    .accessibilityIdentifier("betreff")
                ForEach(modell.nachrichten, id: \.id) { nachricht in
                    Divider()
                    Nachrichtenkarte(nachricht: nachricht, bilder: bilder, sperre: sperre) { art in
                        app.schreiben = .vorlage(kontoId: modell.kontoId, art: art, bezugNachrichtId: nachricht.id)
                    } verweis: { verweis = $0 }
                }
            }
        }
        .overlay {
            if modell.laedt { ProgressView() }
        }
        // Verweise im Text öffnen erst nach Rückfrage.
        .environment(\.openURL, OpenURLAction { adresse in
            verweis = adresse
            return .handled
        })
        .confirmationDialog(
            "Verweis öffnen?",
            isPresented: Binding(get: { verweis != nil }, set: { if !$0 { verweis = nil } }),
            presenting: verweis
        ) { adresse in
            Button("Im Browser öffnen") { oeffnen(adresse) }
        } message: { adresse in
            Text(adresse.absoluteString)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button(modell.markiert ? "Markierung entfernen" : "Markieren", systemImage: modell.markiert ? "star.fill" : "star") {
                    Task { await modell.markieren() }
                }
                Menu("Mehr", systemImage: "ellipsis.circle") {
                    Button("Als ungelesen markieren", systemImage: "envelope.badge") {
                        Task { await modell.ungelesen() }
                    }
                    Menu("Schlummern", systemImage: "alarm") {
                        SchlummerKnoepfe { bis in
                            Task { await modell.schlummern(bis: bis) }
                        } datumWaehlen: {
                            schlummerTag = true
                        }
                    }
                    Menu("Verschieben nach", systemImage: "folder") {
                        ForEach(modell.ordner, id: \.id) { ziel in
                            Button(ziel.beschriftung) {
                                Task { await modell.verschieben(nachOrdnerId: ziel.id) }
                            }
                        }
                    }
                }
                .accessibilityIdentifier("mehr")
            }
            ToolbarItemGroup(placement: .bottomBar) {
                Button("Archivieren", systemImage: "archivebox") {
                    Task { await modell.archivieren() }
                }
                Spacer()
                Button("Löschen", systemImage: "trash") {
                    Task { await modell.loeschen() }
                }
                Spacer()
                Button("Antworten", systemImage: "arrowshape.turn.up.left") {
                    // Wie auf dem Desktop: Antworten meint die letzte Nachricht.
                    if let letzte = modell.nachrichten.last {
                        app.schreiben = .vorlage(kontoId: modell.kontoId, art: .antworten, bezugNachrichtId: letzte.id)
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
        .task { await modell.laden() }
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
}

/// Die Regelliste der WebViews: Ohne sie steht HTML schlicht da, nie ungesperrt.
enum Sperre {
    case laedt, fehlt
    case da(WKContentRuleList)
}
