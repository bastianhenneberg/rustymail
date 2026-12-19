import Foundation
@preconcurrency import RustyMailKern

/// Was in einem Gespräch offen steht. Ein Gespräch ist ein Stapel: Neues ist
/// offen, Bekanntes eine Zeile, viel Bekanntes ein Bündel — wie auf dem
/// Desktop und unter Android.
struct Stapel: Equatable {
    /// Nachrichten, die ganz zu sehen sind.
    var offen: Set<String> = []
    /// Nachrichten, deren zitierter Verlauf gezeigt wird.
    var verlaufOffen: Set<String> = []
    /// Nachrichten, deren wiederholte Signatur ganz gezeigt wird.
    var signaturOffen: Set<String> = []
    /// Ältere gelesene stehen als „N weitere“, bis jemand das Bündel öffnet.
    var buendelOffen = false

    /// Beim Öffnen: die neueste und alle ungelesenen.
    static func anfangs(_ nachrichten: [NachrichtAnsicht]) -> Stapel {
        var offen = Set(nachrichten.filter(\.ungelesen).map(\.id))
        if let letzte = nachrichten.last { offen.insert(letzte.id) }
        return Stapel(offen: offen)
    }
}

extension Set {
    /// Rein, wenn es fehlt, sonst raus.
    mutating func umschalten(_ eintrag: Element) {
        if remove(eintrag) == nil { insert(eintrag) }
    }
}

/// Was im Gespräch untereinander steht.
enum Eintrag: Identifiable {
    case offen(NachrichtAnsicht, bezug: String?)
    case zu(NachrichtAnsicht, bezug: String?)
    case buendel(Int)

    var id: String {
        switch self {
        case let .offen(nachricht, _), let .zu(nachricht, _): nachricht.id
        case .buendel: "buendel"
        }
    }
}

func eintraege(_ nachrichten: [NachrichtAnsicht], _ stapel: Stapel) -> [Eintrag] {
    let gebuendelt: Range<Int>? = stapel.buendelOffen ? nil : buendel(nachrichten.map { stapel.offen.contains($0.id) })
    return nachrichten.enumerated().compactMap { stelle, nachricht -> Eintrag? in
        if let gebuendelt, gebuendelt.contains(stelle) {
            // Das Bündel steht an der Stelle seiner ersten Nachricht.
            return stelle == gebuendelt.lowerBound ? .buendel(gebuendelt.count) : nil
        }
        let auf = bezug(nachrichten, stelle)
        return stapel.offen.contains(nachricht.id) ? .offen(nachricht, bezug: auf) : .zu(nachricht, bezug: auf)
    }
}

/// Welche zugeklappten Nachrichten als „N weitere“ zusammengefasst stehen: in
/// einer Strecke zugeklappter nach der ersten alle bis auf die letzten beiden,
/// und nur, wenn es mindestens zwei sind. Die erste bleibt sichtbar (wie fing
/// es an?), die letzten beiden vor dem Offenen auch (worauf antwortet das?).
func buendel(_ offen: [Bool]) -> Range<Int>? {
    // So viele Zugeklappte hintereinander ergeben ein Bündel; weniger sind
    // schneller gelesen als geöffnet.
    let strecke = 4
    let einzeln = 2
    var anfang = 1
    for stelle in offen.indices.dropFirst() where offen[stelle] {
        if stelle - anfang >= strecke { return anfang..<(stelle - einzeln) }
        anfang = stelle + 1
    }
    return offen.count - anfang >= strecke ? anfang..<(offen.count - einzeln) : nil
}

/// Auf wen eine Nachricht antwortet — nur, wenn es nicht die direkt darüber
/// ist. Dort versteht es sich von selbst; nötig ist der Hinweis, wo ein
/// Seitenstrang ansetzt.
func bezug(_ nachrichten: [NachrichtAnsicht], _ stelle: Int) -> String? {
    guard let auf = nachrichten[stelle].antwortAuf,
          let ziel = nachrichten.first(where: { $0.id == auf }),
          stelle == 0 || nachrichten[stelle - 1].id != ziel.id
    else { return nil }
    return ziel.vonMir ? "auf deine Nachricht" : "auf \(name(ziel.von))"
}

/// Worauf „Antworten“ sich bezieht: die letzte offene Nachricht; sind alle zu, die letzte.
func antwortziel(_ nachrichten: [NachrichtAnsicht], _ stapel: Stapel) -> NachrichtAnsicht? {
    nachrichten.last { stapel.offen.contains($0.id) } ?? nachrichten.last
}

/// Der Anfang des Textes für die Zeile einer zugeklappten Nachricht, ohne Zitate.
func vorschau(_ koerper: Koerper) -> String {
    let text = switch koerper {
    case let .text(inhalt): inhalt
    case let .html(_, textErsatz, _): textErsatz
    }
    let zeilen = text.split(whereSeparator: \.isNewline)
        .map { $0.trimmingCharacters(in: .whitespaces) }
        .filter { !$0.isEmpty && !$0.hasPrefix(">") }
    return String(zeilen.joined(separator: " ").prefix(160))
}

/// Zieht ein offenes Gespräch auf den Stand des Kerns nach. Was schon dasteht,
/// behält seinen Körper; neu sind Flagge, Bezug und Faltung, denn die rechnet
/// der Kern über das ganze Gespräch. Eine eigene Antwort aus „Gesendet“ kommt
/// oft später als ihre Nachfolgerin und rückt an ihre Stelle.
///
/// Ist von dem, was dasteht, nichts mehr im Ordner (anderswo archiviert oder
/// gelöscht), bleibt es stehen: Niemandem wird der Text weggezogen, den er
/// gerade liest.
func nachgezogen(_ bisher: [NachrichtAnsicht], _ frisch: [NachrichtAnsicht]) -> [NachrichtAnsicht] {
    let alte = Dictionary(bisher.map { ($0.id, $0) }, uniquingKeysWith: { erste, _ in erste })
    if !alte.isEmpty, !frisch.contains(where: { alte[$0.id] != nil }) { return bisher }
    return frisch.map { neu in
        guard var steht = alte[neu.id] else { return neu }
        steht.ungelesen = neu.ungelesen
        steht.antwortAuf = neu.antwortAuf
        steht.faltung = neu.faltung
        return steht
    }
    .sorted { $0.gesendetAm < $1.gesendetAm }
}
