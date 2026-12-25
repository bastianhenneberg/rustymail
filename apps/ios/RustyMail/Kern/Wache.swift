@preconcurrency import RustyMailKern

/// Hält die Konten frisch, solange die App vorn ist: je Konto eine
/// `Beobachtung` des Kerns (IMAP IDLE, JMAP-Push, sonst im Takt). Geht die App
/// in den Hintergrund, enden alle — iOS ließe eine Verbindung dort ohnehin
/// nicht stehen. Neue Post im Hintergrund bräuchte APNs und einen Dienst, der
/// für das Gerät wacht; das ist nicht Teil dieser App.
@MainActor
final class Wache {
    private let quelle: any KernQuelle
    private var laufende: [String: any WatchProtocol] = [:]
    private var vorn = false
    /// Der gezeigte Ordner je Konto: Er wird im kurzen Takt nachgefragt.
    private var gezeigt: [String: String] = [:]
    /// Ein Durchgang zur Zeit; Vorder- und Hintergrund wechseln schneller als
    /// eine Anmeldung dauert.
    private var kette: Task<Void, Never>?

    init(quelle: any KernQuelle) {
        self.quelle = quelle
    }

    func vordergrund() {
        nacheinander { wache in
            wache.vorn = true
            await wache.starten()
            for (kontoId, beobachtung) in wache.laufende {
                beobachtung.showFolder(folderId: wache.gezeigt[kontoId])
                beobachtung.nudge()
            }
        }
    }

    /// A network is there again, or another one: see `NetworkReturn`.
    func networkBack() {
        nacheinander { wache in
            guard wache.vorn else { return }
            for beobachtung in wache.laufende.values {
                beobachtung.nudge()
            }
        }
    }

    func hintergrund() {
        nacheinander { wache in
            wache.vorn = false
            for beobachtung in wache.laufende.values {
                beobachtung.stop()
            }
            wache.laufende.removeAll()
        }
    }

    /// Ein Konto kam dazu, ging oder zeigt auf einen anderen Server.
    /// `neuStarten` beendet die Beobachtung eines bearbeiteten Kontos, damit
    /// die neue mit den neuen Verbindungsdaten anfängt.
    func kontenGeaendert(neuStarten: String? = nil) {
        nacheinander { wache in
            if let neuStarten, let alt = wache.laufende.removeValue(forKey: neuStarten) {
                alt.stop()
            }
            if wache.vorn {
                await wache.starten()
            }
        }
    }

    func ordnerZeigen(kontoId: String, ordnerId: String?) {
        gezeigt[kontoId] = ordnerId
        if vorn {
            laufende[kontoId]?.showFolder(folderId: ordnerId)
        }
    }

    private func nacheinander(_ arbeit: @escaping @MainActor @Sendable (Wache) async -> Void) {
        let vorher = kette
        kette = Task { [weak self] in
            await vorher?.value
            guard let self else { return }
            await arbeit(self)
        }
    }

    private func starten() async {
        guard let kern = try? await quelle.kern(), let konten = try? await kern.konten() else { return }
        let ids = Set(konten.map(\.id))
        for weg in laufende.keys where !ids.contains(weg) {
            laufende.removeValue(forKey: weg)?.stop()
        }
        for kontoId in ids where laufende[kontoId] == nil {
            // Scheitert es, meldet das Konto seinen Zustand über die Ereignisse;
            // beim nächsten Vordergrund wird es wieder versucht.
            guard let beobachtung = try? await kern.beobachten(kontoId: kontoId) else { continue }
            beobachtung.showFolder(folderId: gezeigt[kontoId])
            laufende[kontoId] = beobachtung
        }
    }
}
