import Foundation
@preconcurrency import RustyMailKern

/// A conversation as a timeline (#11760, like `apps/desktop/src/verlauf.rs`):
/// a line runs through the sender circles, and where the day changes a row
/// names it, so the messages only carry the time; the first open one of a day
/// has it in that row.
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
        case .oldestFirst: T.sortOldestFirst
        case .newestFirst: T.sortNewestFirst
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
    _ messages: [MessageInfo],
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
                    messages[bundled.lowerBound].sentAt,
                    messages[bundled.upperBound - 1].sentAt
                ))
            }
            continue
        }
        let reply = bezug(messages, position)
        let entry: Eintrag = stapel.offen.contains(message.id) ? .offen(message, bezug: reply) : .zu(message, bezug: reply)
        chronological.append((entry, message.sentAt, message.sentAt))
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

/// Day rows with an open message right below, and those messages, by id: The
/// row carries the time beside the date, the header below leaves it out
/// (#12048). A closed message is one row and keeps its time there.
func timeBesideDate(_ entries: [TimelineEntry]) -> Set<String> {
    var ids: Set<String> = []
    for (row, below) in zip(entries, entries.dropFirst()) {
        if case .day = row, case .entry(.offen) = below { ids.formUnion([row.id, below.id]) }
    }
    return ids
}

/// Where the view scrolls on opening: the first unread message, otherwise the
/// newest — where reading goes on. With its day row right above it, to that
/// one, so the date is in view.
func scrollTarget(_ messages: [MessageInfo], _ entries: [TimelineEntry]) -> String? {
    guard let target = messages.first(where: \.unread) ?? messages.last,
          let position = entries.firstIndex(where: { $0.id == target.id })
    else { return nil }
    if position > 0, case .day = entries[position - 1] { return entries[position - 1].id }
    return entries[position].id
}

/// “Heute”, “Gestern”, “Montag, 21. Dezember”; in another year with the year.
func dayName(_ ms: Int64, now: Date = .now, calendar: Calendar = .current) -> String {
    let date = Date(millisekunden: ms)
    if calendar.isDate(date, inSameDayAs: now) { return T.today }
    if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
        return T.yesterday
    }
    let formatter = DateFormatter()
    formatter.locale = appLocale
    formatter.timeZone = calendar.timeZone
    let sameYear = calendar.component(.year, from: date) == calendar.component(.year, from: now)
    formatter.dateFormat = sameYear ? T.dateDayHeading : T.dateDayHeadingYear
    return formatter.string(from: date)
}

/// Only the time — the date stands in the day row above.
func timeOfDay(_ ms: Int64, zone: TimeZone = .current) -> String {
    let formatter = DateFormatter()
    formatter.locale = appLocale
    formatter.timeZone = zone
    formatter.dateFormat = "HH:mm"
    return formatter.string(from: Date(millisekunden: ms))
}
