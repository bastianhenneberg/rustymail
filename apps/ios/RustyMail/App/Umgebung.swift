import Foundation
import Observation
@preconcurrency import RustyMailKern

/// Woraus die Bildschirme gebaut werden: der Kern samt Tresor und Ereignissen,
/// die Wache über die Konten, die Leiste und die Darstellung.
@MainActor
@Observable
final class Umgebung {
    let quelle: any KernQuelle
    let ereignisse: Ereignisse
    let darstellung: Darstellung
    let reading: ReadingPreferences
    /// Whose accounts the mailbox shows.
    let areaFilter: AreaFilterChoice
    let leiste: Leiste
    let wache: Wache
    private let networkReturn: NetworkReturn
    let gesendet: Gesendetabruf
    /// Suggested replies and folders outlive the conversation's screen.
    let suggestions: Suggestions

    init(
        quelle: any KernQuelle, ereignisse: Ereignisse, darstellung: Darstellung, reading: ReadingPreferences,
        areaFilter: AreaFilterChoice
    ) {
        self.quelle = quelle
        self.ereignisse = ereignisse
        self.darstellung = darstellung
        self.reading = reading
        self.areaFilter = areaFilter
        leiste = Leiste(quelle: quelle)
        let wache = Wache(quelle: quelle)
        self.wache = wache
        networkReturn = NetworkReturn { wache.networkBack() }
        gesendet = Gesendetabruf(quelle: quelle)
        suggestions = Suggestions(quelle: quelle)
    }

    /// Die echte Umgebung: Daten unter „Application Support“, ausgenommen von
    /// der Sicherung — die Post liegt beim Server, die Passwörter im
    /// Schlüsselbund, und eine zurückgespielte Datenbank ohne sie wäre nur
    /// Ballast.
    static func geraet() -> Umgebung {
        let basis = URL.applicationSupportDirectory
        if ProcessInfo.processInfo.arguments.contains("-rm-frisch") {
            // Nur für den Oberflächen-Rundgang: mit leerem Gerät beginnen.
            try? FileManager.default.removeItem(at: basis)
        }
        var postfach = basis.appending(path: "postfach", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: postfach, withIntermediateDirectories: true)
        var ohneSicherung = URLResourceValues()
        ohneSicherung.isExcludedFromBackup = true
        try? postfach.setResourceValues(ohneSicherung)
        let ereignisse = Ereignisse()
        let dienst = (Bundle.main.bundleIdentifier ?? "de.rustymail.app") + ".zugang"
        let quelle = RustKern(datenverzeichnis: postfach, tresor: Schluesselbund(dienst: dienst), hoerer: ereignisse)
        return Umgebung(
            quelle: quelle,
            ereignisse: ereignisse,
            darstellung: Darstellung(datei: basis.appending(path: "darstellung")),
            reading: ReadingPreferences(folder: basis),
            areaFilter: AreaFilterChoice(folder: basis)
        )
    }

    /// Trägt Bestand von vor dem Suchindex nach, stapelweise, bis nichts mehr
    /// fehlt. Jeder Stapel ist für sich gesichert; ein Abbruch kostet nichts.
    func sucheNachtragen() {
        let quelle = quelle
        Task.detached(priority: .background) {
            guard let kern = try? await quelle.kern() else { return }
            while let nachgetragen = try? await kern.sucheNachtragen(anzahl: 200), nachgetragen > 0 {}
        }
    }
}
