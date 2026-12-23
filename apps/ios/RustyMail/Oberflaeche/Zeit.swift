import Foundation

// Zeitangaben wie auf Android und dem Desktop. Das Datum formatiert jede
// Oberfläche selbst; der Kern liefert Unix-Millisekunden.

/// The locale of the language the app's texts are in, for dates and numbers.
/// Not the system's: on a French iPhone the app speaks German or English, and
/// its dates must not say „lundi“ next to German buttons. The patterns come
/// from the String Catalog as well (`T.dateListThisYear` …).
var appLocale: Locale { Locale(identifier: T.localeIdentifier) }

private func format(_ muster: String, _ datum: Date, _ zone: TimeZone) -> String {
    let formatierer = DateFormatter()
    formatierer.locale = appLocale
    formatierer.timeZone = zone
    formatierer.dateFormat = muster
    return formatierer.string(from: datum)
}

private func deutscherKalender(_ zone: TimeZone) -> Calendar {
    var kalender = Calendar(identifier: .gregorian)
    kalender.timeZone = zone
    kalender.locale = appLocale
    // Die Woche beginnt am Montag — „nächste Woche“ ist der nächste Montag.
    kalender.firstWeekday = 2
    return kalender
}

/// In der Liste: heute die Uhrzeit, dieses Jahr Tag und Monat, sonst das Datum.
func kurzeZeit(_ ms: Int64, jetzt: Date = .now, zone: TimeZone = .current) -> String {
    let dann = Date(millisekunden: ms)
    let kalender = deutscherKalender(zone)
    if kalender.isDate(dann, inSameDayAs: jetzt) { return format("HH:mm", dann, zone) }
    if kalender.component(.year, from: dann) == kalender.component(.year, from: jetzt) {
        return format(T.dateListThisYear, dann, zone)
    }
    return format(T.dateListOtherYear, dann, zone)
}

/// Über einer Nachricht: „15. Dezember 2026, 14:03".
func langeZeit(_ ms: Int64, zone: TimeZone = .current) -> String {
    format(T.dateLong, Date(millisekunden: ms), zone)
}

/// In der Zeile über einem Zitat: „15.12.2026 um 14:03", wie auf dem Desktop.
func zitatZeit(_ ms: Int64, zone: TimeZone = .current) -> String {
    format(T.dateQuote, Date(millisekunden: ms), zone)
}

/// „18:00", „morgen 08:00" oder „Mo 21.12. 08:00".
func wannLesbar(bis: Date, jetzt: Date, zone: TimeZone = .current) -> String {
    let kalender = deutscherKalender(zone)
    let uhr = format("HH:mm", bis, zone)
    if kalender.isDate(bis, inSameDayAs: jetzt) { return uhr }
    if let morgen = kalender.date(byAdding: .day, value: 1, to: jetzt), kalender.isDate(bis, inSameDayAs: morgen) {
        return T.tomorrowAt(uhr)
    }
    // Der Wochentag in zwei Buchstaben ohne Punkt, wie auf dem Desktop („Mo 21.12.").
    let wochentage = [
        T.weekdayShortSunday, T.weekdayShortMonday, T.weekdayShortTuesday, T.weekdayShortWednesday,
        T.weekdayShortThursday, T.weekdayShortFriday, T.weekdayShortSaturday,
    ]
    return T.weekdayAndDate(wochentage[kalender.component(.weekday, from: bis) - 1], format(T.dateDayMonthTime, bis, zone))
}

/// Eine Weckzeit zur Auswahl: „Morgen früh · morgen 08:00".
struct Vorschlag: Equatable, Sendable {
    let name: String
    let wann: String
    let bis: Int64
}

private let abend = 18
private let abendBis = 17
private let frueh = 8

/// Dieselben festen Zeiten wie auf dem Desktop und unter Android:
/// - **Heute Abend** 18:00 — nur bis 17:00, sonst lohnt es nicht.
/// - **Morgen früh** 08:00.
/// - **Nächste Woche** Montag 08:00 (auch an einem Montag: der nächste).
/// Sonntags ist „nächste Woche" morgen früh — dann steht es nur einmal da.
func vorschlaege(jetzt: Date, zone: TimeZone = .current) -> [Vorschlag] {
    let kalender = deutscherKalender(zone)
    let heute = kalender.startOfDay(for: jetzt)
    var liste: [Vorschlag] = []
    func dazu(_ name: String, _ tag: Date, _ stunde: Int) {
        guard let bis = kalender.date(bySettingHour: stunde, minute: 0, second: 0, of: tag) else { return }
        let ms = bis.millisekunden
        if bis > jetzt, !liste.contains(where: { $0.bis == ms }) {
            liste.append(Vorschlag(name: name, wann: wannLesbar(bis: bis, jetzt: jetzt, zone: zone), bis: ms))
        }
    }
    if kalender.component(.hour, from: jetzt) < abendBis { dazu(T.thisEvening, heute, abend) }
    if let morgen = kalender.date(byAdding: .day, value: 1, to: heute) { dazu(T.tomorrowMorning, morgen, frueh) }
    if let montag = kalender.nextDate(after: heute, matching: DateComponents(weekday: 2), matchingPolicy: .nextTime) {
        dazu(T.nextWeek, montag, frueh)
    }
    return liste
}

/// Ein frei gewählter Tag: 08:00 an diesem Tag, wie auf dem Desktop.
func amTagFrueh(_ tag: Date, zone: TimeZone = .current) -> Int64 {
    let kalender = deutscherKalender(zone)
    let beginn = kalender.startOfDay(for: tag)
    return (kalender.date(bySettingHour: frueh, minute: 0, second: 0, of: beginn) ?? beginn).millisekunden
}

/// A file size like „1,5 MB“, with the decimal mark of the app's language.
func dateigroesse(_ bytes: UInt64) -> String {
    Int64(clamping: bytes).formatted(.byteCount(style: .file).locale(appLocale))
}
