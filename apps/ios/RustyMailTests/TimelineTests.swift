import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

@Suite("Timeline")
struct TimelineTests {
    private let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "Europe/Berlin")!
        return calendar
    }()

    /// 21.12.2026 00:00 in Berlin, plus hours.
    private func at(day: Int, hour: Int) -> Int64 {
        let date = calendar.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour))!
        return date.millisekunden
    }

    private func mail(_ id: String, _ ms: Int64, unread: Bool = false) -> MessageInfo {
        var one = nachricht(id, ungelesen: unread)
        one.sentAt = ms
        return one
    }

    @Test func aDayRowWhereTheDayChanges() {
        let all = [mail("1", at(day: 21, hour: 9)), mail("2", at(day: 21, hour: 10)), mail("3", at(day: 22, hour: 8))]
        let entries = timeline(all, Stapel(offen: ["1", "2", "3"]), order: .oldestFirst, calendar: calendar)
        #expect(entries.map(\.id) == ["day-\(at(day: 21, hour: 9))", "1", "2", "day-\(at(day: 22, hour: 8))", "3"])
    }

    /// Newest first turns the whole timeline: days, messages, and the day row
    /// names the day of the message right under it.
    @Test func newestFirstTurnsDaysAndMessages() {
        let all = [mail("1", at(day: 21, hour: 9)), mail("2", at(day: 21, hour: 10)), mail("3", at(day: 22, hour: 8))]
        let entries = timeline(all, Stapel(offen: ["1", "2", "3"]), order: .newestFirst, calendar: calendar)
        #expect(entries.map(\.id) == ["day-\(at(day: 22, hour: 8))", "3", "day-\(at(day: 21, hour: 10))", "2", "1"])
    }

    /// The time stands once: beside the date for the open message right below,
    /// at the message itself for a second one of the day and for a closed one.
    @Test func theTimeStandsBesideTheDateForTheOpenMessageBelow() {
        let all = [mail("1", at(day: 20, hour: 9)), mail("2", at(day: 21, hour: 9)), mail("3", at(day: 21, hour: 10))]
        let entries = timeline(all, Stapel(offen: ["2", "3"]), order: .oldestFirst, calendar: calendar)
        #expect(timeBesideDate(entries) == ["day-\(at(day: 21, hour: 9))", "2"])
    }

    /// The bundle is decided in time order, so the same messages are bundled
    /// either way round, and the first message stays visible.
    @Test func theBundleIsTheSameInBothDirections() {
        let all = (1...7).map { mail("\($0)", at(day: 21, hour: $0)) }
        let stapel = Stapel.anfangs(all)
        let oldest = timeline(all, stapel, order: .oldestFirst, calendar: calendar).map(\.id)
        let newest = timeline(all, stapel, order: .newestFirst, calendar: calendar).map(\.id)
        #expect(oldest == ["day-\(at(day: 21, hour: 1))", "1", "buendel", "5", "6", "7"])
        #expect(newest == ["day-\(at(day: 21, hour: 7))", "7", "6", "5", "buendel", "1"])
    }

    /// A bundle names no day; after it, a day row only comes if the day changes.
    @Test func afterABundleOnlyARealChangeOfDay() {
        let all = [mail("1", at(day: 20, hour: 9))] + (2...5).map { mail("\($0)", at(day: 21, hour: $0)) } + [mail("6", at(day: 21, hour: 20)), mail("7", at(day: 22, hour: 9))]
        let entries = timeline(all, Stapel.anfangs(all), order: .oldestFirst, calendar: calendar).map(\.id)
        #expect(entries == ["day-\(at(day: 20, hour: 9))", "1", "buendel", "5", "6", "day-\(at(day: 22, hour: 9))", "7"])
    }

    @Test func scrollsToTheFirstUnreadOrItsDay() {
        let all = [mail("1", at(day: 21, hour: 9)), mail("2", at(day: 22, hour: 9), unread: true), mail("3", at(day: 22, hour: 10), unread: true)]
        let entries = timeline(all, Stapel.anfangs(all), order: .oldestFirst, calendar: calendar)
        #expect(scrollTarget(all, entries) == "day-\(at(day: 22, hour: 9))")
        let read = all.map { var one = $0; one.unread = false; return one }
        let sameDay = timeline(read, Stapel.anfangs(read), order: .oldestFirst, calendar: calendar)
        // Nothing unread: the newest, which shares its day row with the one above.
        #expect(scrollTarget(read, sameDay) == "3")
    }

    @Test func dayNames() {
        let now = Date(millisekunden: at(day: 23, hour: 12))
        #expect(dayName(at(day: 23, hour: 1), now: now, calendar: calendar) == "Heute")
        #expect(dayName(at(day: 22, hour: 23), now: now, calendar: calendar) == "Gestern")
        #expect(dayName(at(day: 21, hour: 8), now: now, calendar: calendar) == "Montag, 21. Dezember")
        let lastYear = calendar.date(from: DateComponents(year: 2025, month: 3, day: 4, hour: 8))!.millisekunden
        #expect(dayName(lastYear, now: now, calendar: calendar) == "Dienstag, 4. März 2025")
    }
}
