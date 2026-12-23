import Foundation
import Testing
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Every key of the String Catalog in German and in English, as Xcode compiled
/// it into the app (`de.lproj`, `en.lproj`). cargo test already checks the
/// catalog's JSON (crates/mail-texts); this checks what reaches the device.
/// The unit tests run in German (`build.sh`: `-testLanguage de`).
@Suite("TextsComplete")
struct TextsCompleteTests {
    /// Fewer keys than this means the tables were not found or not compiled,
    /// not that the texts are gone (an empty table makes every check pass).
    private static let atLeast = 330

    @Test func everyKeyInBothLanguages() throws {
        let german = try #require(table("de"))
        let english = try #require(table("en"))
        #expect(german.count >= Self.atLeast, "only \(german.count) keys in de.lproj")
        #expect(missingKeys(german, english).isEmpty, "missing in en: \(missingKeys(german, english))")
        #expect(missingKeys(english, german).isEmpty, "missing in de: \(missingKeys(english, german))")
        for (key, value) in german.merging(english, uniquingKeysWith: { a, _ in a }) {
            #expect(!value.isEmpty && value != key, "\(key) has no text")
        }
    }

    /// Counter-proof: the check finds a key that one language lacks, and an
    /// empty or missing table is not taken for a complete one.
    @Test func theCheckFindsAMissingKey() {
        #expect(missingKeys(["reply": "Antworten", "send": "Senden"], ["reply": "Reply"]) == ["send"])
        #expect(table("xx") == nil)
    }

    @Test func accessorsGiveTextNotKeys() {
        #expect(T.reply == "Antworten")
        #expect(T.selectedCount(3) == "3 ausgewählt")
        #expect(T.dateQuote == "dd.MM.yyyy 'um' HH:mm")
    }

    /// A plural with a second placeholder: the number still picks the form.
    @Test func pluralWithTwoPlaceholders() throws {
        #expect(T.threadsMovedTo(1, "Rechnungen") == "1 Gespräch verschoben nach Rechnungen")
        #expect(T.threadsMovedTo(3, "Rechnungen") == "3 Gespräche verschoben nach Rechnungen")
        #expect(T.threadsSnoozedUntil(1, "morgen") == "1 Gespräch schlummert bis morgen")
        #expect(T.threadsSnoozedUntil(3, "morgen") == "3 Gespräche schlummern bis morgen")
        #expect(T.receiptSomeStay("3 Gespräche archiviert", 1) == "3 Gespräche archiviert — 1 davon ohne Message-ID, die bleiben")
        let english = try #require(Bundle.main.path(forResource: "en", ofType: "lproj").flatMap(Bundle.init(path:)))
        let format = english.localizedString(forKey: "threads_moved_to", value: nil, table: nil)
        #expect(String.localizedStringWithFormat(format, 1, "Bills") == "1 conversation moved to Bills")
        #expect(String.localizedStringWithFormat(format, 3, "Bills") == "3 conversations moved to Bills")
    }

    @Test func theLanguageFollowsTheResolvedLocalization() {
        #expect(appLanguage(["en"]) == .english)
        #expect(appLanguage(["en-GB", "de"]) == .english)
        #expect(appLanguage(["de"]) == .german)
        #expect(appLanguage([]) == .german)
    }

    // MARK: helpers

    /// Keys and texts of one compiled language: plain strings and plurals.
    private func table(_ language: String) -> [String: String]? {
        guard let folder = Bundle.main.path(forResource: language, ofType: "lproj") else { return nil }
        var texts: [String: String] = [:]
        if let plain = NSDictionary(contentsOfFile: folder + "/Localizable.strings") as? [String: String] {
            texts.merge(plain) { a, _ in a }
        }
        if let plurals = NSDictionary(contentsOfFile: folder + "/Localizable.stringsdict") as? [String: Any] {
            for key in plurals.keys { texts[key] = texts[key] ?? "plural" }
        }
        return texts.isEmpty ? nil : texts
    }

    private func missingKeys(_ reference: [String: String], _ other: [String: String]) -> [String] {
        reference.keys.filter { other[$0] == nil }.sorted()
    }
}
