import SwiftUI
@preconcurrency import RustyMailKern

/// Ein Gespräch, älteste Nachricht zuerst, jede in der schlichten
/// Block-Darstellung des Kerns. HTML-Mails lassen sich im Original öffnen.
struct GespraechBildschirm: View {
    @Environment(AppModell.self) private var app
    @Environment(\.openURL) private var oeffnen
    let umgebung: Umgebung
    let betreff: String
    @State private var modell: GespraechModell
    @State private var schlummerTag = false
    @State private var verweis: URL?

    init(umgebung: Umgebung, ordnerId: String, threadId: String, betreff: String, markiert: Bool) {
        self.umgebung = umgebung
        self.betreff = betreff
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
            LazyVStack(alignment: .leading, spacing: 16) {
                Text(betreff.isEmpty ? "(ohne Betreff)" : betreff)
                    .font(.title3.bold())
                    .accessibilityIdentifier("betreff")
                ForEach(modell.nachrichten, id: \.id) { nachricht in
                    Nachrichtenkarte(nachricht: nachricht) { art in
                        app.schreiben = .vorlage(kontoId: modell.kontoId, art: art, bezugNachrichtId: nachricht.id)
                    } original: {
                        app.oeffnen(.original(
                            ordnerId: modell.ordnerId, threadId: modell.threadId,
                            nachrichtId: nachricht.id, betreff: nachricht.betreff
                        ))
                    }
                    Divider()
                }
            }
            .padding()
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

/// Eine Nachricht: Kopf, Text, Anhänge, und was man mit ihr tun kann.
private struct Nachrichtenkarte: View {
    let nachricht: NachrichtAnsicht
    let schreiben: (Schreibart) -> Void
    let original: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(nachricht.von.name.flatMap { $0.isEmpty ? nil : $0 } ?? nachricht.von.adresse)
                        .font(.headline)
                    if !nachricht.an.isEmpty {
                        Text("An: " + nachricht.an.map { $0.name ?? $0.adresse }.joined(separator: ", "))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                }
                Spacer()
                Text(langeZeit(nachricht.gesendetAm))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Koerperansicht(koerper: nachricht.koerper)
            let anhaenge = nachricht.anhaenge.filter { !$0.inline }
            if !anhaenge.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(anhaenge, id: \.id) { anhang in
                        Label(
                            "\(anhang.dateiname) · \(ByteCountFormatter.string(fromByteCount: Int64(anhang.groesse), countStyle: .file))",
                            systemImage: "paperclip"
                        )
                        .font(.footnote)
                    }
                }
            }
            HStack {
                Menu("Antworten", systemImage: "arrowshape.turn.up.left") {
                    Button("Antworten", systemImage: "arrowshape.turn.up.left") { schreiben(.antworten) }
                    Button("Allen antworten", systemImage: "arrowshape.turn.up.left.2") { schreiben(.allenAntworten) }
                    Button("Weiterleiten", systemImage: "arrowshape.turn.up.right") { schreiben(.weiterleiten) }
                }
                if case .html = nachricht.koerper {
                    Button("Original", systemImage: "doc.richtext", action: original)
                        .accessibilityIdentifier("originalOeffnen")
                }
            }
            .buttonStyle(.bordered)
            .font(.footnote)
        }
    }
}
