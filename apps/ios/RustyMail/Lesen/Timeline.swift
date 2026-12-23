import Foundation
@preconcurrency import RustyMailKern

/// A conversation as a timeline (#11760, like `apps/desktop/src/verlauf.rs`):
/// a line runs through the sender circles, and where the day changes a row
/// names it, so the messages only carry the time.
///
/// Here stands WHAT is shown in which order, as plain functions the unit tests
/// check without a screen. `GespraechBildschirm` draws it.

/// Which way the timeline runs. Belongs to the device, like the appearance.
enum TimeOrder: String, CaseIterable, Sendable {
    /// Oldest at the top, newest at the bottom: the default, as before.
    case oldestFirst = "oldest_first"
    case newestFirst = "newest_first"

    var name: String {
        switch self {
        case .oldestFirst: "Älteste zuerst"
        case .newestFirst: "Neueste zuerst"
        }
    }
}

/// What stands in the timeline, top to bottom.
enum TimelineEntry: Identifiable {
    /// A new day begins; the time of a message on that day.
    case day(Int64)
    case entry(Eintrag)

    var id: String {
        switch self {
        case let .day(ms): "day-\(ms)"
        case let .entry(eintrag): eintrag.id
        }
    }
}

/// The entries in display order. Bundling is decided on the chronological
/// order — the first message and the two before an open one stay visible, in
/// either direction — and only then turned round.
func timeline(
    _ messages: [NachrichtAnsicht],
    _ stapel: Stapel,
    order: TimeOrder,
    calendar: Calendar = .current
) -> [TimelineEntry] {
    let bundled: Range<Int>? = stapel.buendelOffen ? nil : buendel(messages.map { stapel.offen.contains($0.id) })
    // Every entry with the times at its two ends, oldest end first.
    var chronological: [(entry: Eintrag, oldest: Int64, newest: Int64)] = []
    for (position, message) in messages.enumerated() {
        if let bundled, bundled.contains(position) {
            if position == bundled.lowerBound {
                chronological.append((
                    .buendel(bundled.count),
                    messages[bundled.lowerBound].gesendetAm,
                    messages[bundled.upperBound - 1].gesendetAm
                ))
            }
            continue
        }
        let reply = bezug(messages, position)
        let entry: Eintrag = stapel.offen.contains(message.id) ? .offen(message, bezug: reply) : .zu(message, bezug: reply)
        chronological.append((entry, message.gesendetAm, message.gesendetAm))
    }
    let shown = order == .oldestFirst ? chronological : chronological.reversed()

    var result: [TimelineEntry] = []
    var lastDay: Date?
    for item in shown {
        let (entering, leaving) = order == .oldestFirst ? (item.oldest, item.newest) : (item.newest, item.oldest)
        if case .buendel = item.entry {
            // A bundle names no day of its own; after it, a new day only
            // begins if it really changes.
            lastDay = calendar.startOfDay(for: Date(millisekunden: leaving))
        } else {
            let day = calendar.startOfDay(for: Date(millisekunden: entering))
            if day != lastDay { result.append(.day(entering)) }
            lastDay = day
        }
        result.append(.entry(item.entry))
    }
    return result
}

/// Where the view scrolls on opening: the first unread message, otherwise the
/// newest — where reading goes on. With its day row right above it, to that
/// one, so the date is in view.
func scrollTarget(_ messages: [NachrichtAnsicht], _ entries: [TimelineEntry]) -> String? {
    guard let target = messages.first(where: \.ungelesen) ?? messages.last,
          let position = entries.firstIndex(where: { $0.id == target.id })
    else { return nil }
    if position > 0, case .day = entries[position - 1] { return entries[position - 1].id }
    return entries[position].id
}

/// “Heute”, “Gestern”, “Montag, 21. Dezember”; in another year with the year.
func dayName(_ ms: Int64, now: Date = .now, calendar: Calendar = .current) -> String {
    let date = Date(millisekunden: ms)
    if calendar.isDate(date, inSameDayAs: now) { return "Heute" }
    if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
        return "Gestern"
    }
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "de_DE")
    formatter.timeZone = calendar.timeZone
    let sameYear = calendar.component(.year, from: date) == calendar.component(.year, from: now)
    formatter.dateFormat = sameYear ? "EEEE, d. MMMM" : "EEEE, d. MMMM yyyy"
    return formatter.string(from: date)
}

/// Only the time — the date stands in the day row above.
func timeOfDay(_ ms: Int64, zone: TimeZone = .current) -> String {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "de_DE")
    formatter.timeZone = zone
    formatter.dateFormat = "HH:mm"
    return formatter.string(from: Date(millisekunden: ms))
}
